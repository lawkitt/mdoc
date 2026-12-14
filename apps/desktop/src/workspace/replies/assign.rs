//! Giving an alias that restores no one a name, in one saved reply alone
//! (#1785): a click on it in the Reply page or a box's Reply view opens a
//! menu of the names its reply's table offers, and the choice is written
//! as a job of the writer (ADR 0130). Nothing remembers Leave unresolved.
use super::text;
use crate::ui::{self, MenuPanel};
use crate::workspace::Workspace;
use crate::workspace::saving::{autosave::Write, document_writer::Target};
use gpui::{AnyElement, Context, Pixels, Point, Window, div, prelude::*, px};
use mdoc_vault::ReplyChoice;

/// Whose reply an alias was clicked in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Assigned {
    /// The box of tab `tab`: its draft is saved first.
    Box(u64),
    /// The Reply page's saved reply.
    Page(String),
}

/// A name chosen for an alias, waiting for its write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) struct Assign {
    from: Assigned,
    alias: String,
    name: String,
}

/// The open menu: the alias as written, and its choices.
pub(in crate::workspace) struct AliasMenu {
    from: Assigned,
    alias: String,
    choices: Vec<ReplyChoice>,
    at: Point<Pixels>,
}

impl Workspace {
    /// Offer the names `alias` may be given in its saved reply, in a menu
    /// at `at`. A box with no saved reply yet offers none: its save comes
    /// as its text settles.
    pub(in crate::workspace) fn open_alias_menu(
        &mut self,
        from: Assigned,
        alias: String,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(vault) = self.vault.vault().cloned() else {
            return;
        };
        let reply = match &from {
            Assigned::Page(id) => Some(id.clone()),
            Assigned::Box(tab) => {
                (self.tab_view(*tab)).and_then(|view| view.read(cx).reply.saved_id())
            }
        };
        let Some(reply) = reply else {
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
            from,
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
    fn choose_alias_name(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.reply_menu.take() else {
            return;
        };
        if let Some(focus) = self.menus.menu_return.take() {
            window.focus(&focus, cx);
        }
        let assign = Assign {
            from: menu.from,
            alias: menu.alias,
            name,
        };
        self.document_writer.next_op += 1;
        let target = Target::Op(self.document_writer.next_op);
        self.queue_write(target, Write::Assign(assign), window, cx);
        cx.notify();
    }

    /// Give the alias its name at the head of the writer's queue: a box's
    /// draft is saved first, where it was pasted, then the reply it saved
    /// takes the name; the page and every box that hold it read it again.
    pub(in crate::workspace) fn run_assign(
        &mut self,
        assign: Assign,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(vault) = self.vault.vault().cloned() else {
            return;
        };
        let reply = match &assign.from {
            Assigned::Page(id) => Some(id.clone()),
            // A draft that could not be saved says why.
            Assigned::Box(tab) => match self.save_box(*tab, false, &vault, window, cx) {
                Ok(id) => id,
                Err(_) => return,
            },
        };
        let Some(reply) = reply else {
            return;
        };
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
                    .text_size(px(12.))
                    .text_color(p.header_muted)
                    .child(text::who_is(&menu.alias)),
            );
        if menu.choices.is_empty() {
            panel = panel.child(
                div()
                    .px_2()
                    .py_1()
                    .text_size(px(13.))
                    .text_color(p.header_muted)
                    .child(text::NO_NAMES_TO_CHOOSE),
            );
        }
        for (at, choice) in menu.choices.iter().enumerate() {
            let name = choice.name.clone();
            panel = panel.child(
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
            ui::control("reply-alias-leave", text::LEAVE_UNRESOLVED, theme, true)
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
            )
            .into_any_element(),
        )
    }
}
