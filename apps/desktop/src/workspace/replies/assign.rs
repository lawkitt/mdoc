//! Giving an alias that restores no one a name, in one saved reply alone
//! (#1785): a click on it in the Reply page or a box's Reply view opens a
//! menu of the names its reply's table offers, and the choice is written
//! as a job of the writer (ADR 0130), for that reply by its id. A box's
//! draft is saved before its menu opens, so the names are those of the
//! reply it saved, where the document is (#1804 review). Nothing
//! remembers Leave unresolved; any navigation closes the menu.
use super::text;
use crate::ui::{self, MenuPanel};
use crate::workspace::Workspace;
use crate::workspace::saving::autosave::Write;
use gpui::{AnyElement, Context, Pixels, Point, Window, div, prelude::*, px};
use mdoc_session::writer::Target;
use mdoc_vault::ReplyChoice;

/// An alias clicked in tab `tab`'s box: its draft is saved first, where
/// it was pasted, and the menu offers the names of the reply that saved.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workspace) struct BoxMenu {
    tab: u64,
    alias: String,
    at: Point<Pixels>,
}

/// A name chosen for an alias of saved reply `reply`, waiting for its
/// write: it names that reply whatever its box holds by then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) struct Assign {
    reply: String,
    alias: String,
    name: String,
}

/// The open menu: the reply, the alias as written, and its choices.
pub(in crate::workspace) struct AliasMenu {
    reply: String,
    alias: String,
    choices: Vec<ReplyChoice>,
    at: Point<Pixels>,
}

impl Workspace {
    /// An alias that restores no one, clicked in tab `tab`'s box: the box
    /// is saved at the head of the writer's queue before its menu opens.
    pub(in crate::workspace) fn queue_box_alias_menu(
        &mut self,
        tab: u64,
        alias: String,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.vault.vault().is_none() {
            return;
        }
        self.document_writer.next_op += 1;
        let target = Target::Op(self.document_writer.next_op);
        let menu = BoxMenu { tab, alias, at };
        self.queue_write(target, Write::BoxAliasMenu(menu), window, cx);
    }

    /// Save the box, then offer the names its saved reply's table gives.
    /// A draft that could not be saved says why, and no menu opens.
    pub(in crate::workspace) fn run_box_alias_menu(
        &mut self,
        menu: BoxMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(vault) = self.vault.vault().cloned() else {
            return;
        };
        if let Some(view) = self.tab_view(menu.tab) {
            view.update(cx, |view, _| view.reply.unsave_forgotten());
        }
        if let Ok(Some(reply)) = self.save_box(menu.tab, false, &vault, window, cx) {
            self.open_alias_menu(reply, menu.alias, menu.at, window, cx);
        }
    }

    /// Offer the names `alias` may be given in saved reply `reply`, in a
    /// menu at `at`.
    pub(in crate::workspace) fn open_alias_menu(
        &mut self,
        reply: String,
        alias: String,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(vault) = self.vault.vault().cloned() else {
            return;
        };
        let choices = match vault.reply_choices(&reply, &alias) {
            Ok(choices) => choices,
            Err(error) => {
                self.notices.post(text::could_not_assign(error));
                cx.notify();
                return;
            }
        };
        self.menus.menu_return = window.focused(cx);
        self.reply_menu = Some(AliasMenu {
            reply,
            alias,
            choices,
            at,
        });
        window.focus(&self.menus.menu_focus, cx);
        cx.notify();
    }

    /// Esc, or Leave unresolved: the menu closes and focus goes back.
    fn close_alias_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reply_menu = None;
        if let Some(focus) = self.menus.menu_return.take() {
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// A name chosen: the menu closes, and the write waits its turn.
    pub(in crate::workspace) fn choose_alias_name(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = self.reply_menu.take() else {
            return;
        };
        if let Some(focus) = self.menus.menu_return.take() {
            window.focus(&focus, cx);
        }
        let assign = Assign {
            reply: menu.reply,
            alias: menu.alias,
            name,
        };
        self.document_writer.next_op += 1;
        let target = Target::Op(self.document_writer.next_op);
        self.queue_write(target, Write::Assign(assign), window, cx);
        cx.notify();
    }

    /// Give the alias its name in its reply at the head of the writer's
    /// queue; the page and every box that hold that reply read it again.
    pub(in crate::workspace) fn run_assign(
        &mut self,
        assign: Assign,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(vault) = self.vault.vault().cloned() else {
            return;
        };
        let reply = assign.reply;
        match vault.assign_reply_alias(&reply, &assign.alias, &assign.name) {
            Ok(assigned) => {
                if let Some(page) = self.reply_page.as_mut()
                    && page.id == assigned.id
                {
                    page.loaded = Ok(assigned);
                    page.made_from = None;
                    self.refresh_reply_page(cx);
                }
                let views: Vec<_> = (self.tabs.iter())
                    .filter_map(|tab| tab.view().cloned())
                    .filter(|view| view.read(cx).reply.saved_id().as_deref() == Some(&reply))
                    .collect();
                for view in views {
                    self.reread_box_reply(&view, cx);
                }
            }
            Err(error) => self.notices.post(text::could_not_assign(error)),
        }
        cx.notify();
    }

    /// The menu of names, when open: who the alias is in this reply.
    pub(in crate::workspace) fn alias_menu_view(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.reply_menu.as_ref()?;
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let mut panel = ui::panel("reply-alias-menu", theme)
            .when(cfg!(test), |v| {
                v.debug_selector(|| "reply-alias-menu".into())
            })
            .menu_focus(
                &self.menus.menu_focus,
                "UiPanel UiMenu",
                cx,
                |this, window, cx| this.close_alias_menu(window, cx),
            )
            .flex()
            .flex_col()
            .p_2()
            .gap_1()
            .max_w(px(320.))
            .menu_dismiss(cx, |this, _, _, cx| {
                this.reply_menu = None;
                cx.notify();
            })
            .child(
                div()
                    .px_2()
                    .py_1()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(p.header_muted)
                    .child(text::who_is(&menu.alias)),
            );
        if menu.choices.is_empty() {
            panel = panel.child(
                div()
                    .px_2()
                    .py_1()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
                    .text_color(p.header_muted)
                    .child(crate::i18n::t(text::NO_NAMES_TO_CHOOSE)),
            );
        }
        // A long list scrolls; the question and Leave unresolved stay.
        let mut list = div()
            .id("reply-alias-choices")
            .flex()
            .flex_col()
            .gap_1()
            .max_h(px(320.))
            .overflow_y_scroll();
        for (at, choice) in menu.choices.iter().enumerate() {
            let name = choice.name.clone();
            list = list.child(
                ui::control(
                    ("reply-alias-choice", at),
                    choice.wording.clone(),
                    theme,
                    true,
                )
                .when(cfg!(test), move |v| {
                    v.debug_selector(move || format!("reply-alias-choice-{at}"))
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.choose_alias_name(name.clone(), window, cx)
                })),
            );
        }
        panel = panel.child(ui::menu_divider(theme)).child(
            ui::control(
                "reply-alias-leave",
                crate::i18n::t(text::LEAVE_UNRESOLVED),
                theme,
                true,
            )
            .when(cfg!(test), |v| {
                v.debug_selector(|| "reply-alias-leave".into())
            })
            .on_click(cx.listener(|this, _, window, cx| this.close_alias_menu(window, cx))),
        );
        Some(
            ui::popover(
                ui::Placement {
                    corner: None,
                    position: Some(menu.at),
                    margin: None,
                },
                2,
                panel,
                cx,
            )
            .into_any_element(),
        )
    }
}
