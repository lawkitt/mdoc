//! "Same as…" of a name: the Project's other names of its category, searched by
//! their words, their number or a label the user gave. The details then compare
//! the two.
use crate::names::Row;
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
pub(in crate::workspace) struct SameAsMenu {
    project: String,
    /// The name it is about.
    id: Number,
    search: Entity<SearchInput>,
    scroll: gpui::ScrollHandle,
    at: Point<Pixels>,
    _typed: gpui::Subscription,
}

impl Workspace {
    /// Offer the names that name `id` of `project` can be one with, in a menu
    /// at `at`, its search focused.
    pub(in crate::workspace) fn open_same_as_menu(
        &mut self,
        project: &str,
        id: Number,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.opening_menu(window, cx);
        let theme = self.window.theme.clone();
        let search = cx.new(|cx| {
            SearchInput::new(cx)
                .with_theme(theme)
                .with_placeholder(text::SEARCH_NAMES)
        });
        let typed = cx.subscribe(&search, |this, _, _: &SearchInputEvent, cx| {
            if let Some(menu) = &this.project_ui.same_as_menu {
                menu.scroll.set_offset(Point::default());
            }
            cx.notify();
        });
        window.focus(&search.read(cx).focus_handle(cx), cx);
        self.project_ui.same_as_menu = Some(SameAsMenu {
            project: project.to_owned(),
            id,
            search,
            scroll: Default::default(),
            at,
            _typed: typed,
        });
        cx.notify();
    }

    /// The names the open menu lists: those that may be the same first, then
    /// by the alphabet.
    fn same_as_names(&self, menu: &SameAsMenu, cx: &gpui::App) -> Vec<Row> {
        let Some(names) = self.project_names(&menu.project) else {
            return Vec::new();
        };
        let Some(own) = names.row(menu.id) else {
            return Vec::new();
        };
        let typed = menu.search.read(cx).value().trim().to_lowercase();
        let asked = |one: &Row, other: &Row| {
            (names.asked(one)).is_some_and(|asked| asked.fits.contains(&other.name.number))
        };
        let mut rows: Vec<Row> = (names.rows.iter())
            .filter(|row| {
                row.name.category == own.name.category && row.name.number != own.name.number
            })
            .filter(|row| {
                mdoc_session::names::alias_has(&row.name.alias, row.name.category, &typed)
                    || (row.words()).any(|words| words.to_lowercase().contains(&typed))
            })
            .cloned()
            .collect();
        rows.sort_by_cached_key(|row| {
            let may = asked(own, row) || asked(row, own);
            (!may, row.title.to_lowercase(), row.name.number)
        });
        rows
    }

    /// The name chosen: the details compare the two.
    fn choose_same_as(&mut self, other: Number, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.project_ui.same_as_menu.take() else {
            return;
        };
        self.menus.menu_return = None;
        self.compare_names(menu.id, Some(other), window, cx);
    }

    /// The open menu.
    pub(in crate::workspace) fn same_as_menu_view(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.project_ui.same_as_menu.as_ref()?;
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let targets = self.same_as_names(menu, cx);
        let first = targets.first().map(|row| row.name.number);
        let search = menu.search.clone();
        let mut list = div()
            .id("project-same-as-names")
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
        for other in targets {
            let number = other.name.number;
            let (alias, places) = (&other.name.alias, text::places(other.places()));
            let says = format!("{}, {alias}, {places}", other.title);
            let quiet = |words: String, color| {
                div()
                    .flex_shrink_0()
                    .text_size(ui::tokens::text(ui::tokens::TEXT_SMALL))
                    .text_color(color)
                    .child(words)
            };
            let id = SharedString::from(format!("project-same-as-{number}"));
            let focus = self.menus.row(&id, cx);
            let row = ui::control(id.clone(), "", theme, true)
                .aria_label(says)
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(other.title.clone()),
                )
                .child(quiet(alias.clone(), theme.applied()))
                .child(quiet(other.places().to_string(), p.header_muted))
                .h(px(ui::tokens::MENU_ROW_HEIGHT))
                .flex_shrink_0()
                .when(cfg!(test), move |v| {
                    v.debug_selector(move || id.to_string())
                })
                .on_click(
                    cx.listener(move |this, _, window, cx| this.choose_same_as(number, window, cx)),
                );
            list = list.child(ui::menu_row_focus(row, focus, &menu.scroll, window, theme));
        }
        let panel = ui::panel("project-same-as-menu", theme)
            .when(cfg!(test), |v| {
                v.debug_selector(|| "project-same-as-menu".into())
            })
            .role(gpui::Role::Menu)
            .aria_label(crate::i18n::t(text::SAME_AS))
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
                        this.choose_same_as(first, window, cx);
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
                this.project_ui.same_as_menu = None;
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
