//! Saying who an alias is, in one saved reply alone (#1785): a click on it in
//! the Reply page, or on the name it restores, opens a menu of the names it
//! may mean, and the choice is stored for that reply. Nothing remembers Leave
//! unresolved; any navigation closes the menu.
use super::text;
use crate::ui::{self, MenuPanel};
use crate::workspace::Workspace;
use gpui::{AnyElement, Context, Pixels, Point, Window, div, prelude::*, px};
use mdoc_pii::rules::Number;
use mdoc_session::open::OpenReply;

/// The open menu: the reply, where the alias is in it, whether that restores
/// a name now, and its choices.
pub(in crate::workspace) struct AliasMenu {
    reply: OpenReply,
    alias: std::ops::Range<usize>,
    read: bool,
    choices: Vec<(Number, String)>,
    scroll: gpui::ScrollHandle,
    at: Point<Pixels>,
}

/// The id of the row of `name` in the menu.
fn row(name: Number) -> String {
    format!("alias-{name}")
}

impl Workspace {
    /// Offer the names that the alias shown at `start` of the page's reply may
    /// be given, in a menu at `at`.
    pub(in crate::workspace) fn open_alias_menu(
        &mut self,
        start: usize,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(vault), Some(page)) = (self.vault.vault(), self.reply_page.as_ref()) else {
            return;
        };
        let mut reply = match OpenReply::open(vault, &page.id) {
            Ok(reply) => reply,
            Err(error) => {
                self.notices.post(text::could_not_assign(error));
                cx.notify();
                return;
            }
        };
        // It reads otherwise since: the click was on what is gone.
        let alias = (reply.restored() == page.restored)
            .then(|| reply.alias_at(start))
            .flatten();
        let Some(alias) = alias else {
            return self.refresh_reply_page(cx);
        };
        let read = !reply.unread().contains(&alias);
        let choices = reply.choices(&alias);
        let first = choices.first().map(|(name, _)| row(*name));
        self.opening_menu(window, cx);
        self.reply_menu = Some(AliasMenu {
            reply,
            alias,
            read,
            choices,
            scroll: Default::default(),
            at,
        });
        self.menus.open_on(first.as_deref(), window, cx);
        cx.notify();
    }

    /// The names changed: the open menu lists them as they are now, and goes
    /// where another window wrote its reply.
    pub(in crate::workspace) fn refresh_alias_menu(&mut self) {
        let (Some(mut menu), Some(vault)) = (self.reply_menu.take(), self.vault.vault()) else {
            return;
        };
        if matches!(menu.reply.follow(vault), Ok(false)) {
            menu.read = !menu.reply.unread().contains(&menu.alias);
            menu.choices = menu.reply.choices(&menu.alias);
            self.reply_menu = Some(menu);
        }
    }

    /// Esc, or Leave unresolved: the menu closes and focus goes back.
    fn close_alias_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reply_menu = None;
        if let Some(focus) = self.menus.menu_return.take() {
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// A name chosen: the alias has it in that reply, which is read again.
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
        if let Err(error) = menu.reply.tell(&vault, menu.alias, name) {
            self.notices.post(text::could_not_assign(error));
        }
        self.reread_replies(cx);
        cx.notify();
    }

    /// The menu of names, when open: who the alias is in this reply.
    pub(in crate::workspace) fn alias_menu_view(
        &self,
        window: &Window,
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
                "UiPanel UiMenu MenuList",
                cx,
                |this, window, cx| this.close_alias_menu(window, cx),
            )
            .capture_key_down(cx.listener(|this, event, window, cx| {
                this.menus.is_return(event, window, cx);
            }))
            .tab_group()
            .tab_stop(false)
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
                    .child(text::who_is(&menu.reply.text()[menu.alias.clone()])),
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
        // A long list scrolls; the question and Leave unresolved stay. Its
        // height cuts a name in the middle, at every interface size, so that
        // it says that there are more. A row: its line, padding and gap.
        let line = crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY) * 1.618;
        let row_height = line + px(12.);
        let mut list = div()
            .id("reply-alias-choices")
            .track_scroll(&menu.scroll)
            .flex()
            .flex_col()
            .gap_1()
            .max_h(row_height * 9.5)
            .overflow_y_scroll();
        for (at, choice) in menu.choices.iter().enumerate() {
            let (name, words) = choice.clone();
            let item =
                ui::control(("reply-alias-choice", at), words, theme, true)
                    .when(cfg!(test), move |v| {
                        v.debug_selector(move || format!("reply-alias-choice-{at}"))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.choose_alias_name(name, window, cx)
                    }));
            let focus = self.menus.row(&row(name), cx);
            // The first may be who is meant: the mouse, which opened the menu,
            // shows no row as chosen.
            list = list.child(match window.last_input_was_keyboard() {
                true => ui::menu_row_focus(item, focus, &menu.scroll, window, theme),
                false => ui::reveal_focus(item.track_focus(&focus), focus, menu.scroll.clone()),
            });
        }
        panel = panel.child(list).child(ui::menu_divider(theme)).child(
            ui::control(
                "reply-alias-leave",
                crate::i18n::t(match menu.read {
                    true => ui::text::CANCEL,
                    false => text::LEAVE_UNRESOLVED,
                }),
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
