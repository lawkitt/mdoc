//! "Merge with…" of a row in the names list: the Project's other names of
//! its category, searched by their words, their number or a label the user gave.
//! The row then shows as the one chosen, as with its Merge.
use super::names::Refusal;
use crate::names::alias_has;
use crate::ui::text_field::{SearchInput, SearchInputEvent};
use crate::ui::{self, MenuPanel};
use crate::workspace::Workspace;
use crate::workspace::projects::text;
use gpui::{
    AnyElement, Context, Entity, Focusable, Pixels, Point, SharedString, Window, div, prelude::*,
    px,
};
use mdoc_pii::rules::Number;

/// The open menu.
pub(in crate::workspace) struct MergeMenu {
    project: String,
    /// The row's name, and all that it stood for as the menu opened.
    id: Number,
    row: Vec<Number>,
    search: Entity<SearchInput>,
    scroll: gpui::ScrollHandle,
    at: Point<Pixels>,
    _typed: gpui::Subscription,
}

impl Workspace {
    /// Offer the names that name `id` of `project` may be merged with, in a
    /// menu at `at`, its search focused.
    pub(in crate::workspace) fn open_merge_menu(
        &mut self,
        project: &str,
        id: Number,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.opening_menu(window, cx);
        let row = self.names_of_row(project, id);
        let theme = self.window.theme.clone();
        let search = cx.new(|cx| {
            SearchInput::new(cx)
                .with_theme(theme)
                .with_placeholder(text::SEARCH_NAMES)
        });
        let typed = cx.subscribe(&search, |this, _, _: &SearchInputEvent, cx| {
            if let Some(menu) = &this.project_ui.merge_menu {
                menu.scroll.set_offset(Point::default());
            }
            cx.notify();
        });
        window.focus(&search.read(cx).focus_handle(cx), cx);
        self.project_ui.merge_menu = Some(MergeMenu {
            project: project.to_owned(),
            id,
            row,
            search,
            scroll: Default::default(),
            at,
            _typed: typed,
        });
        cx.notify();
    }

    /// The names the open menu lists, each as its row reads.
    fn merge_targets(&self, menu: &MergeMenu, cx: &gpui::App) -> Vec<(Number, String)> {
        let Some(names) = self.project_names(&menu.project) else {
            return Vec::new();
        };
        let Some(own) = names.row(menu.id) else {
            return Vec::new();
        };
        let typed = menu.search.read(cx).value().trim().to_lowercase();
        (names.rows.iter())
            .filter(|row| {
                row.name.category == own.name.category && row.name.number != own.name.number
            })
            .filter(|row| {
                alias_has(&row.name.alias, row.name.category, &typed)
                    || (row.words()).any(|words| words.to_lowercase().contains(&typed))
            })
            .map(|row| {
                let words = row.words().next().unwrap_or_default();
                (
                    row.name.number,
                    text::identity_line(&row.name.alias, &words),
                )
            })
            .collect()
    }

    /// All names of the row that shows `id` as its name.
    fn names_of_row(&self, project: &str, id: Number) -> Vec<Number> {
        let names = self.project_names(project);
        let row = names.as_ref().and_then(|names| names.row(id));
        let row = row.filter(|row| row.name.number == id);
        row.map(|row| row.ids().collect()).unwrap_or_default()
    }

    /// The name chosen: the row shows as it, and has the focus. A row that
    /// another window changed since stays as it is, and says so.
    fn choose_merge_name(&mut self, into: Number, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.project_ui.merge_menu.take() else {
            return;
        };
        self.menus.menu_return = None;
        let row = self.names_of_row(&menu.project, menu.id);
        if row.is_empty() || row != menu.row {
            self.answer(&menu.project, menu.id, Err(Refusal::Changed), cx);
            return self.focus_rename(&menu.project, menu.id, window, cx);
        }
        self.merge_project_name(&menu.project, menu.id, into, window, cx);
        self.focus_rename(&menu.project, into, window, cx);
    }

    /// The open menu.
    pub(in crate::workspace) fn merge_menu_view(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.project_ui.merge_menu.as_ref()?;
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let targets = self.merge_targets(menu, cx);
        let first = targets.first().map(|(number, _)| *number);
        let search = menu.search.clone();
        let mut list = div()
            .id("project-merge-targets")
            .track_scroll(&menu.scroll)
            .flex()
            .flex_col()
            // Half of the ninth row shows that the rest scroll.
            .max_h(px(8.5 * ui::tokens::MENU_ROW_HEIGHT))
            .overflow_y_scroll();
        if targets.is_empty() {
            list = list.child(
                div()
                    .px_2()
                    .py_1()
                    .text_color(p.header_muted)
                    .child(crate::i18n::t(text::NO_NAMES_MATCH)),
            );
        }
        for (number, line) in targets {
            let id = SharedString::from(format!("project-merge-into-{number}"));
            let focus = self.menus.row(&id, cx);
            let row = ui::control(id.clone(), line, theme, true)
                .h(px(ui::tokens::MENU_ROW_HEIGHT))
                .flex_shrink_0()
                .when(cfg!(test), move |v| {
                    v.debug_selector(move || id.to_string())
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.choose_merge_name(number, window, cx)
                }));
            list = list.child(ui::menu_row_focus(row, focus, &menu.scroll, window, theme));
        }
        let panel = ui::panel("project-merge-menu", theme)
            .when(cfg!(test), |v| {
                v.debug_selector(|| "project-merge-menu".into())
            })
            .role(gpui::Role::Menu)
            .aria_label(crate::i18n::t(text::MERGE_WITH))
            .menu_focus(
                &self.menus.menu_focus,
                "UiPanel UiMenu MenuList",
                cx,
                |this, window, cx| {
                    this.close_menus(window, cx);
                    cx.stop_propagation();
                },
            )
            // Return in the search takes the first name it found.
            .capture_key_down(
                cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                    let typed = !search.read(cx).value().trim().is_empty();
                    if event.keystroke.key == "enter"
                        && typed
                        && search.read(cx).focus_handle(cx).is_focused(window)
                        && let Some(first) = first
                    {
                        this.choose_merge_name(first, window, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .tab_group()
            .tab_stop(false)
            .flex()
            .flex_col()
            .p_1()
            .gap_1()
            .w(px(320.))
            .text_size(ui::tokens::text(ui::tokens::TEXT_BODY))
            .menu_dismiss(cx, |this, _, _, cx| {
                this.project_ui.merge_menu = None;
                cx.notify();
            })
            .child(
                div()
                    .border_1()
                    .border_color(p.border)
                    .rounded(px(ui::tokens::RADIUS_SMALL))
                    .p_1()
                    .child(menu.search.clone()),
            )
            .child(list);
        Some(
            ui::popover(
                ui::Placement {
                    corner: Some(gpui::Anchor::TopRight),
                    position: Some(menu.at),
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
