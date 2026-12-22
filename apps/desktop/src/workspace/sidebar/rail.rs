//! Compact navigation is one Tab stop. Commands reuse the shell's actions,
//! and a reveal draws the same Library as the expanded sidebar.
use super::{state::Reveal, text, tree::Row, tree_ui::DocumentDrag, view::openable_drag};
use crate::commands::{shortcuts, table};
use crate::i18n::t;
use crate::ui::{self, Icon, MenuItem, style};
use crate::workspace::{Workspace, object_menu::MenuOf, palette::OpenPalette};
use gpui::{
    Animation, AnimationExt, AnyElement, Context, ExternalPaths, MouseButton, Window, div,
    prelude::*, px,
};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Button {
    Search,
    Home,
    Projects,
    Unfiled,
    Appearance,
    Help,
    More,
    Settings,
}

impl Button {
    fn order(window: &Window) -> &'static [Self] {
        use Button::*;
        if window.viewport_size().height < px(520.) {
            &[Search, Home, Projects, Unfiled, More, Settings]
        } else {
            &[Search, Home, Projects, Unfiled, Appearance, Help, Settings]
        }
    }

    fn menu(self) -> Option<MenuOf> {
        match self {
            Self::Home => Some(MenuOf::HomeAdd),
            Self::Projects => Some(MenuOf::Projects),
            Self::Unfiled => Some(MenuOf::Unfiled),
            Self::More => Some(MenuOf::AppearanceHelp),
            _ => None,
        }
    }
}

impl Workspace {
    pub(in crate::workspace) fn rail_menu_items(&self, menu: &MenuOf) -> Vec<MenuItem> {
        let available = self.home_unavailable().is_none();
        let item = |id, icon, command: table::Command| {
            MenuItem::new(id, icon, t(command.label), 0, move |window, cx| {
                window.dispatch_action(command.action(), cx)
            })
            .shortcut(command.key())
        };
        match menu {
            MenuOf::Projects => vec![
                item("rail-new-project", Icon::FolderPlus, table::NEW_PROJECT)
                    .enabled(available, None),
                item("rail-open-project", Icon::Folder, table::OPEN_PROJECT),
            ],
            MenuOf::Unfiled => vec![
                item("rail-new-document", Icon::FilePlus, table::NEW).enabled(available, None),
                item("rail-import", Icon::Open, table::OPEN).enabled(available, None),
            ],
            MenuOf::AppearanceHelp => vec![
                MenuItem::new(
                    "rail-theme",
                    self.theme_icon(),
                    t(style::theme_switch_label(self.window.theme_choice.next())),
                    0,
                    |window, cx| {
                        window.dispatch_action(Box::new(crate::workspace::ToggleTheme), cx)
                    },
                ),
                MenuItem::new("rail-help", Icon::Help, t("Help ↗"), 0, |_, cx| {
                    cx.open_url(crate::commands::menus::HELP_URL)
                }),
            ],
            _ => unreachable!("only rail menus"),
        }
    }

    /// A resize can remove either the whole rail or just the overflow
    /// button. Never strand focus in a control that is no longer mounted.
    pub(in crate::workspace) fn restore_rail_focus(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .sidebar_controls
            .rail
            .iter()
            .position(|f| f.is_focused(window))
        else {
            return;
        };
        if self.sidebar.temporary() || self.sidebar.visible() {
            window.focus(&self.sidebar_controls.panel_toggle_focus, cx);
        } else if !self.sidebar.compact() {
            window.focus(&self.sidebar_controls.collapsed_toggle_focus, cx);
        } else {
            let order = Button::order(window);
            if !order.iter().any(|b| *b as usize == index) {
                window.focus(&self.sidebar_controls.rail[order[4] as usize], cx);
            }
        }
    }

    pub(super) fn rail(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let order = Button::order(window);
        let stop = order
            .iter()
            .copied()
            .find(|b| self.sidebar_controls.rail[*b as usize].is_focused(window))
            .unwrap_or(Button::Search);
        let mut rail = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(style::CARD_MARGIN + style::HEADER_HEIGHT + 6.))
            .pb_2()
            .gap_1();
        for (index, &button) in order.iter().enumerate() {
            if index == 4 {
                rail = rail.child(div().flex_1());
            }
            rail = rail.child(self.rail_button(button, button == stop, cx));
        }
        rail.into_any_element()
    }

    fn rail_button(&self, button: Button, stop: bool, cx: &mut Context<Self>) -> AnyElement {
        use Button::*;
        let theme = self.window.theme.get();
        let (icon, label, action): (_, _, Option<Box<dyn gpui::Action>>) = match button {
            Search => (
                Icon::Search,
                text::SEARCH_OR_RUN,
                Some(Box::new(OpenPalette)),
            ),
            Home => (Icon::Home, text::HOME, Some(table::HOME.action())),
            Projects => (Icon::Folder, text::PROJECTS, None),
            Unfiled => (Icon::Inbox, text::UNFILED, None),
            Appearance => (
                self.theme_icon(),
                style::theme_label(self.window.theme_choice),
                None,
            ),
            Help => (Icon::Help, "Help ↗", None),
            More => (Icon::More, text::APPEARANCE_HELP, None),
            Settings => (
                Icon::Settings,
                text::SETTINGS,
                Some(table::SETTINGS.action()),
            ),
        };
        let label = t(label);
        let tip = action.map_or_else(|| label.to_owned(), |a| shortcuts::tip(label, &*a));
        let focus = &self.sidebar_controls.rail[button as usize];
        let bounds = std::rc::Rc::new(std::cell::Cell::new(gpui::Bounds::default()));
        let drawn = bounds.clone();
        let keyboard = bounds.clone();
        let selected = button == Home && self.showing_home(cx)
            || button == Projects && self.project_ui.page.is_some();
        let palette = theme.sidebar_palette();
        let index = button as usize;
        let control = ui::focus_ring(("rail", index), theme)
            .role(gpui::Role::Button)
            .aria_label(label)
            .key_context("UiControl SidebarRow")
            .tab_index(0)
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .cursor_pointer()
            .when(selected, |v| v.bg(theme.sidebar_row_selected()))
            .on_hover(cx.listener(move |this, over, _, cx| {
                if *over {
                    this.sidebar_controls.hovered = Some(index);
                } else if this.sidebar_controls.hovered == Some(index) {
                    this.sidebar_controls.hovered = None;
                }
                cx.notify();
            }))
            .when(
                !selected && self.sidebar_controls.hovered == Some(index),
                |v| {
                    let fill = div()
                        .absolute()
                        .inset_0()
                        .rounded(px(7.))
                        .bg(palette.placeholder_bg);
                    if cx.reduce_motion() {
                        v.child(fill)
                    } else {
                        v.child(
                            fill.with_animation(
                                ("rail-hover", index),
                                Animation::new(Duration::from_millis(80))
                                    .with_max_fps(ui::tokens::MOTION_FPS)
                                    .with_easing(gpui::ease_out_quint()),
                                |v, delta| v.opacity(delta),
                            ),
                        )
                    }
                },
            )
            .child(
                gpui::svg()
                    .data(icon.data())
                    .size(px(ui::tokens::ICON))
                    .text_color(if selected {
                        palette.header_fg
                    } else {
                        palette.header_muted
                    }),
            )
            .track_focus(&focus.clone().tab_stop(stop))
            .tab_stop(stop)
            .size(px(34.))
            .rounded(px(7.))
            .relative()
            .when(!self.context_menu_open(), |v| {
                v.tooltip(style::tooltip(tip, theme))
                    .tooltip_show_delay(Duration::from_millis(400))
            })
            .child(
                gpui::canvas(move |b, _, _| drawn.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .when(
                button == Settings && crate::app::updater::state(cx).marks_settings(),
                |v| {
                    v.child(
                        div()
                            .absolute()
                            .right_0()
                            .top_0()
                            .size(px(ui::tokens::NOTICE_DOT))
                            .rounded_full()
                            .bg(theme.sidebar_warning()),
                    )
                },
            )
            .on_action(
                cx.listener(move |this, _: &ui::SidebarPrevious, window, cx| {
                    this.step_rail(button, -1, window, cx)
                }),
            )
            .on_action(cx.listener(move |this, _: &ui::SidebarNext, window, cx| {
                this.step_rail(button, 1, window, cx)
            }))
            .when_some(button.menu(), |v, menu| {
                let right = menu.clone();
                v.on_action(cx.listener(move |this, _: &ui::SidebarMenu, window, cx| {
                    this.open_object_menu(
                        menu.clone(),
                        keyboard.get().bottom_right(),
                        false,
                        window,
                        cx,
                    );
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                        window.prevent_default();
                        this.open_object_menu(right.clone(), e.position, false, window, cx);
                    }),
                )
            })
            .on_click(cx.listener(move |this, _, window, cx| match button {
                Search => this.open_palette(window, cx),
                Home => this.show_home(window, cx),
                Projects | Unfiled => this.reveal_section(button, window, cx),
                Appearance => this.cycle_theme(window, cx),
                Help => cx.open_url(crate::commands::menus::HELP_URL),
                More => this.open_object_menu(
                    MenuOf::AppearanceHelp,
                    bounds.get().top_right(),
                    false,
                    window,
                    cx,
                ),
                Settings => {
                    this.focus_active(window, cx);
                    this.show_settings(window, cx);
                }
            }));
        match button {
            Projects => control
                .on_drag_move(
                    cx.listener(|this, e: &gpui::DragMoveEvent<ExternalPaths>, _, cx| {
                        let over =
                            e.bounds.contains(&e.event.position) && openable_drag(e.drag(cx));
                        this.hover_projects(over, cx);
                    }),
                )
                .into_any_element(),
            Unfiled => control
                .drag_over::<ExternalPaths>(move |v, _, _, _| v.bg(theme.sidebar_row_selected()))
                .drag_over::<DocumentDrag>(move |v, _, _, _| v.bg(theme.sidebar_row_selected()))
                .can_drop(super::can_drop_files)
                .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                    cx.stop_propagation();
                    this.drop_files(paths, window, cx)
                }))
                .on_drop(cx.listener(|this, drag: &DocumentDrag, window, cx| {
                    this.drop_document(drag.id.clone(), None, window, cx)
                }))
                .into_any_element(),
            _ => control.into_any_element(),
        }
    }

    fn step_rail(&self, button: Button, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let order = Button::order(window);
        if let Some(index) = order.iter().position(|b| *b == button)
            && let Some(next) = order.get(index.saturating_add_signed(delta))
        {
            window.focus(&self.sidebar_controls.rail[*next as usize], cx);
            cx.notify();
        }
    }

    fn reveal_section(&mut self, button: Button, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar_controls.reveal_return =
            Some(self.sidebar_controls.rail[button as usize].clone());
        self.sidebar.reveal(Reveal::Navigation);
        let now = self.tree_now();
        let unfiled = button == Button::Unfiled;
        let label = if unfiled {
            Row::UnfiledLabel
        } else {
            Row::ProjectsLabel
        };
        let index = now
            .rows
            .iter()
            .position(|r| r == &label)
            .unwrap_or_default();
        // With no Projects the tree inserts its empty state after the label.
        self.sidebar_controls
            .sidebar_scroll
            .scroll_to_top_of_item(index + usize::from(unfiled && now.projects.is_empty()));
        let row = now.rows.get(index + 1).and_then(Row::key);
        self.tree.set_cursor(row.clone());
        let focus = if let Some(key) = row {
            self.tree_focus(&key, cx)
        } else if unfiled && self.tree_has_vault() {
            self.sidebar_controls.panel_new_focus.clone()
        } else {
            self.sidebar_controls.panel_toggle_focus.clone()
        };
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Dropping the task cancels the dwell, including a leave and immediate
    /// re-entry. A file drag must never change focus or the document's Outline.
    fn hover_projects(&mut self, over: bool, cx: &mut Context<Self>) {
        if !over {
            self.sidebar_controls.hover_reveal = None;
        } else if self.sidebar_controls.hover_reveal.is_none() && !self.modal_open(cx) {
            self.sidebar_controls.hover_reveal = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(450))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if cx.has_active_drag() && this.sidebar.compact() && !this.modal_open(cx) {
                        this.sidebar.reveal(Reveal::FileDrag);
                        this.sidebar_controls
                            .sidebar_scroll
                            .scroll_to_top_of_item(0);
                        this.home.drop = None;
                        cx.notify();
                    }
                });
            }));
        }
    }
}
