//! The one menu of a document, a Project or a reply (#1431): its ⋯ and its
//! row's right-click open the same list. Each kind builds its list beside
//! its own actions; this module opens, draws and closes it.

use super::Workspace;
use crate::ui::{self, MenuPanel};
use gpui::{AnyElement, Context, Pixels, Point, Window, prelude::*, px};
use mdoc_store::document_id::VaultId;

/// What the menu acts on.
#[derive(Clone, PartialEq)]
pub(in crate::workspace) enum MenuOf {
    Document(VaultId),
    /// An open document the Vault doesn't hold yet, by its tab.
    Tab(u64),
    Project(String),
    Reply(String),
    /// A name of a Project, by its number.
    Name(String, mdoc_pii::rules::Number),
    /// The categories a name of a Project can have; none: the one being added.
    NameCategory(String, Option<mdoc_pii::rules::Number>),
    /// Home's Add: documents, a Project or a reply (#1435).
    HomeAdd,
    Projects,
    Unfiled,
    AppearanceHelp,
}

/// The open menu.
pub(in crate::workspace) struct ObjectMenu {
    pub(in crate::workspace) of: MenuOf,
    /// Where it opens: the pointer, or the bottom right corner of the ⋯
    /// it hangs under.
    pub(in crate::workspace) at: Point<Pixels>,
    pub(in crate::workspace) under_button: bool,
    /// The tab whose header ⋯ opened it: that button shows pressed.
    pub(in crate::workspace) tab: Option<u64>,
    /// Opened on a card: its document alone, whatever the sidebar chose.
    pub(in crate::workspace) single: bool,
    /// The button that opened it, whose press toggles it.
    pub(in crate::workspace) button: Option<gpui::Bounds<Pixels>>,
}

impl Workspace {
    /// Open the menu of `of` at `at`, under a ⋯ when `under_button`.
    pub(in crate::workspace) fn open_object_menu(
        &mut self,
        of: MenuOf,
        at: Point<Pixels>,
        under_button: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu_for_tab(of, at, under_button, None, window, cx);
    }

    /// A card's right-click menu at `at`: its own object only.
    pub(in crate::workspace) fn open_card_menu(
        &mut self,
        of: MenuOf,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_object_menu(of, at, false, window, cx);
        if let Some(menu) = self.object_menu.as_mut() {
            menu.single = true;
        }
    }

    pub(in crate::workspace) fn open_menu_for_tab(
        &mut self,
        of: MenuOf,
        at: Point<Pixels>,
        under_button: bool,
        tab: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.quit_flow.quitting() {
            return;
        }
        self.opening_menu(window, cx);
        self.object_menu = Some(ObjectMenu {
            of,
            at,
            under_button,
            tab,
            single: false,
            button: None,
        });
        window.focus(&self.menus.menu_focus, cx);
        cx.notify();
    }

    /// The header ⋯ of tab `tab`, its corner at `at`: its document's menu,
    /// or, open already, closed.
    pub(in crate::workspace) fn toggle_tab_menu(
        &mut self,
        tab: u64,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .object_menu
            .as_ref()
            .is_some_and(|menu| menu.tab == Some(tab))
        {
            self.close_object_menu(true, window, cx);
            return;
        }
        let of = match self.tab_document(tab, cx) {
            Some(document) => MenuOf::Document(document),
            None => MenuOf::Tab(tab),
        };
        self.open_menu_for_tab(of, at, true, Some(tab), window, cx);
    }

    /// Close the menu; with `refocus`, focus goes back where it was.
    pub(in crate::workspace) fn close_object_menu(
        &mut self,
        refocus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.object_menu.take().is_none() {
            return;
        }
        if let Some(focus) = self.menus.menu_return.take().filter(|_| refocus) {
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// The shown document's ⋯ looks pressed while its menu, or the move
    /// menu that menu opened under it, is open.
    pub(in crate::workspace) fn sync_more_pressed(&mut self, cx: &mut Context<Self>) {
        // A header ⋯'s menu goes with its document: once another shows, or
        // Home, it closes.
        let active = (!self.showing_overview(cx)).then(|| self.tabs.active());
        if (self.object_menu.as_ref()).is_some_and(|menu| menu.tab.is_some() && menu.tab != active)
        {
            self.object_menu = None;
        }
        let under_more =
            self.sidebar_controls.move_menu_right && self.sidebar_controls.document_menu.is_some();
        let pressed = (self.object_menu.as_ref().and_then(|menu| menu.tab)).or(under_more
            .then_some(self.sidebar_controls.move_menu)
            .flatten());
        let views: Vec<_> = (self.tabs.iter())
            .filter_map(|tab| Some((tab.id(), tab.view()?.clone())))
            .collect();
        for (tab, view) in views {
            let on = pressed == Some(tab);
            if view.read(cx).more_open != on {
                view.update(cx, |view, cx| {
                    view.more_open = on;
                    cx.notify();
                });
            }
        }
    }

    /// The open menu, over the page it was opened on.
    pub(in crate::workspace) fn object_menu_view(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.object_menu.as_ref()?;
        let items = match &menu.of {
            MenuOf::Document(document) => self.document_menu_list(Ok(document), menu, cx),
            MenuOf::Tab(tab) => self.document_menu_list(Err(*tab), menu, cx),
            MenuOf::Project(project) => self.project_menu_list(project, cx),
            MenuOf::Reply(reply) => self.reply_menu_list(reply, cx),
            MenuOf::Name(project, name) => self.name_menu_list(project, *name, cx),
            MenuOf::NameCategory(project, name) => self.category_menu_list(project, *name, cx),
            MenuOf::HomeAdd => self.home_add_menu_list(),
            MenuOf::Projects | MenuOf::Unfiled | MenuOf::AppearanceHelp => {
                self.rail_menu_items(&menu.of)
            }
        };
        let theme = self.window.theme.get();
        let workspace = cx.entity().downgrade();
        let close = move |window: &mut Window, cx: &mut gpui::App| {
            workspace
                .update(cx, |this, cx| this.close_object_menu(true, window, cx))
                .ok();
        };
        let tab = menu.tab;
        let panel = ui::panel("object-menu", theme)
            .when(cfg!(test), |v| v.debug_selector(|| "object-menu".into()))
            .role(gpui::Role::Menu)
            .menu_focus(
                &self.menus.menu_focus,
                "UiPanel UiMenu MenuList",
                cx,
                |this, window, cx| this.close_object_menu(true, window, cx),
            )
            .tab_group()
            .tab_stop(false)
            .p_1()
            .rounded(px(ui::tokens::RADIUS_CONTROL))
            .menu_dismiss(cx, move |this, event, window, cx| {
                // A press on the ⋯ that opened it is that button's toggle.
                let on_button = (tab.and_then(|tab| this.tab_view(tab)))
                    .is_some_and(|view| view.read(cx).more_bounds.get().contains(&event.position))
                    || (this.object_menu.as_ref().and_then(|menu| menu.button))
                        .is_some_and(|button| button.contains(&event.position));
                if !on_button {
                    this.close_object_menu(false, window, cx);
                }
            })
            .children(ui::menu(items, theme, close));
        Some(
            ui::popover(
                ui::Placement {
                    // Under a ⋯ it hangs from the button's right edge.
                    corner: menu.under_button.then_some(gpui::Anchor::TopRight),
                    position: Some(if menu.under_button {
                        menu.at + gpui::point(px(0.), px(4.))
                    } else {
                        menu.at
                    }),
                    margin: Some(px(8.)),
                },
                2,
                panel,
                cx,
            )
            .into_any_element(),
        )
    }
}
