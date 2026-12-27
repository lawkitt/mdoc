//! Giving an alias that restores no one a name, in one saved reply alone
//! (#1785): a click on it in the Reply page or a box's Reply view opens a
//! menu of the names it may mean, and the choice is stored for that reply. A
//! box's draft is saved before its menu opens. Nothing remembers Leave
//! unresolved; any navigation closes the menu.
use super::text;
use crate::ui::{self, MenuPanel};
use crate::workspace::Workspace;
use gpui::{AnyElement, Context, Pixels, Point, Window, div, prelude::*, px};
use mdoc_pii::{rules::Number, view::as_read};
use mdoc_session::open::OpenReply;

/// The open menu: the reply, the alias as written, and its choices.
pub(in crate::workspace) struct AliasMenu {
    reply: OpenReply,
    alias: String,
    choices: Vec<(Number, String)>,
    at: Point<Pixels>,
}

impl Workspace {
    /// An alias that restores no one, clicked in tab `tab`'s box: the box
    /// is saved before its menu opens. A draft that could not be saved says
    /// why, and no menu opens.
    pub(in crate::workspace) fn open_box_alias_menu(
        &mut self,
        tab: u64,
        alias: String,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.save_box(tab, cx) {
            Ok(Some(reply)) => self.open_alias_menu(&reply, alias, at, window, cx),
            Ok(None) => {}
            Err(why) => {
                self.notices.post(text::could_not_save(why));
                cx.notify();
            }
        }
    }

    /// Offer the names `alias` may be given in saved reply `reply`, in a
    /// menu at `at`.
    pub(in crate::workspace) fn open_alias_menu(
        &mut self,
        reply: &str,
        alias: String,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(vault) = self.vault.vault().cloned() else {
            return;
        };
        let mut reply = match OpenReply::open(&vault, reply) {
            Ok(reply) => reply,
            Err(error) => {
                self.notices.post(text::could_not_assign(error));
                cx.notify();
                return;
            }
        };
        let choices = reply.choices();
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

    /// A name chosen: the alias has it in that reply, which the page and every
    /// box that hold it read again.
    pub(in crate::workspace) fn choose_alias_name(
        &mut self,
        name: Number,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(mut menu), Some(vault)) = (self.reply_menu.take(), self.vault.vault().cloned())
        else {
            return;
        };
        if let Some(focus) = self.menus.menu_return.take() {
            window.focus(&focus, cx);
        }
        if let Err(error) = menu.reply.tell(&vault, &menu.alias, name) {
            self.notices.post(text::could_not_assign(error));
        }
        for (_, view) in self.open_views() {
            if view.read(cx).reply.saved_id() == Some(menu.reply.id()) {
                self.reread_box_reply(&view, cx);
            }
        }
        self.refresh_reply_page(cx);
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
            let (name, words) = (choice.0, as_read(&choice.1).into_owned());
            list = list.child(
                ui::control(("reply-alias-choice", at), words, theme, true)
                    .when(cfg!(test), move |v| {
                        v.debug_selector(move || format!("reply-alias-choice-{at}"))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.choose_alias_name(name, window, cx)
                    })),
            );
        }
        panel = panel.child(list).child(ui::menu_divider(theme)).child(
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
