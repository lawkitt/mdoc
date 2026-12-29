//! A popover menu's rows: a row with its icon, shortcut and tick, one that
//! says why it is off, and the divider; and [`menu`], which draws a list of
//! [`MenuItem`]s as every ⋯ and right-click menu does (#1431).

use crate::ui::{Control, Icon, focus_ring, style::Theme};
use gpui::{AnyElement, SharedString, div, prelude::*, px};
use std::rc::Rc;

/// What a menu row does when chosen.
pub type MenuRun = Rc<dyn Fn(&mut gpui::Window, &mut gpui::App)>;

/// One action of a menu. A thing's ⋯ menu and its right-click menu are
/// drawn from the same list, so they offer the same actions.
#[derive(Clone)]
pub struct MenuItem {
    pub id: SharedString,
    pub icon: Option<Icon>,
    pub label: SharedString,
    pub shortcut: Option<SharedString>,
    pub checked: Option<bool>,
    pub enabled: bool,
    /// Why it is off, said under its label.
    pub reason: Option<SharedString>,
    /// Red, and last, after a divider.
    pub destructive: bool,
    /// Rows of one group sit together; a divider parts groups.
    pub group: u8,
    pub run: MenuRun,
}

impl MenuItem {
    pub fn new(
        id: impl Into<SharedString>,
        icon: Icon,
        label: impl Into<SharedString>,
        group: u8,
        run: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            icon: Some(icon),
            label: label.into(),
            shortcut: None,
            checked: None,
            enabled: true,
            reason: None,
            destructive: false,
            group,
            run: Rc::new(run),
        }
    }

    /// A row of its words alone, as where all would have the same icon.
    pub fn plain(self) -> Self {
        Self { icon: None, ..self }
    }

    pub fn shortcut(self, shortcut: Option<SharedString>) -> Self {
        Self { shortcut, ..self }
    }

    pub fn checked(self, checked: bool) -> Self {
        Self {
            checked: Some(checked),
            ..self
        }
    }

    /// Off when `enabled` is false, saying `reason` if there is one.
    pub fn enabled(self, enabled: bool, reason: Option<&'static str>) -> Self {
        Self {
            enabled,
            reason: reason.filter(|_| !enabled).map(SharedString::from),
            ..self
        }
    }

    /// Ticked when `here`: where a picker's thing is now.
    pub fn when_here(self, here: bool) -> Self {
        if here { self.checked(true) } else { self }
    }

    pub fn destructive(self) -> Self {
        Self {
            destructive: true,
            ..self
        }
    }
}

/// `items` in the order a menu shows them: by group, the destructive ones
/// last.
fn menu_order(mut items: Vec<MenuItem>) -> Vec<MenuItem> {
    items.sort_by_key(|item| (item.destructive, item.group));
    items
}

/// The rows of a menu of `items`, a divider between groups and before the
/// destructive row. A chosen row runs `close` first, then its action.
pub fn menu(
    items: Vec<MenuItem>,
    theme: Theme,
    close: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> Vec<AnyElement> {
    let close: MenuRun = Rc::new(close);
    let mut rows = Vec::new();
    let mut last: Option<(bool, u8)> = None;
    for item in menu_order(items) {
        let place = (item.destructive, item.group);
        if last.is_some_and(|last| last != place) {
            rows.push(menu_divider(theme).into_any_element());
        }
        last = Some(place);
        let row = menu_item(item, theme, close.clone());
        rows.push(row.into_any_element());
    }
    rows
}

/// The row of `item`: chosen, it runs `close`, then its action. Disabled,
/// it stays visible and does nothing.
pub fn menu_item(item: MenuItem, theme: Theme, close: MenuRun) -> Control {
    let (run, enabled, id) = (item.run.clone(), item.enabled, item.id.clone());
    menu_row_with(
        item.id,
        item.icon,
        item.label,
        item.shortcut,
        item.checked,
        theme,
        item.enabled,
        item.reason,
        item.destructive,
    )
    .when(cfg!(test), move |v| {
        v.debug_selector(move || id.to_string())
    })
    .on_click(move |_, window, cx| {
        if enabled {
            close(window, cx);
            run(window, cx);
        }
    })
}

/// One row of a popover menu: label, optional check and shortcut.
pub fn menu_row(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    shortcut: Option<gpui::SharedString>,
    checked: Option<bool>,
    theme: Theme,
    enabled: bool,
) -> Control {
    menu_row_with(
        id, None, label, shortcut, checked, theme, enabled, None, false,
    )
}

/// A menu row that, when disabled, says why under its label. Screen readers
/// hear the same reason as the row's description.
pub fn menu_row_because(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    checked: Option<bool>,
    theme: Theme,
    enabled: bool,
    reason: Option<gpui::SharedString>,
) -> Control {
    menu_row_with(
        id, None, label, None, checked, theme, enabled, reason, false,
    )
}

/// A menu row with its leading `icon`; a tick takes the icon's place. A
/// destructive row is red, its icon too.
#[allow(clippy::too_many_arguments)]
fn menu_row_with(
    id: impl Into<gpui::ElementId>,
    icon: Option<Icon>,
    label: impl Into<gpui::SharedString>,
    shortcut: Option<gpui::SharedString>,
    checked: Option<bool>,
    theme: Theme,
    enabled: bool,
    reason: Option<gpui::SharedString>,
    destructive: bool,
) -> Control {
    let p = theme.pdf_style();
    // Red only for a destructive row that can run: a disabled one is grey.
    let ink = if destructive && enabled {
        theme.palette().destructive
    } else {
        p.header_fg
    };
    let label = label.into();
    let reason = reason.filter(|_| !enabled);
    // Disabled rows fade their label and shortcut; the reason stays legible.
    let fade = if enabled {
        1.
    } else {
        super::tokens::DISABLED_OPACITY
    };
    // A tick takes the icon's place; a row with neither keeps the space.
    let lead = match checked {
        Some(true) => Some(Icon::Check),
        _ => icon,
    };
    focus_ring(id, theme)
        .role(gpui::Role::MenuItem)
        .aria_label(label.clone())
        .when_some(checked, |v, checked| {
            v.aria_toggled(super::Check::of(checked).toggled())
        })
        .when_some(reason.clone(), |v, reason| {
            v.aria_description(super::text::unavailable(reason))
        })
        .key_context("UiControl")
        .tab_index(0)
        .flex()
        .items_center()
        .gap_2()
        .text_color(ink)
        .min_w(px(super::tokens::MENU_WIDTH))
        .px_2()
        .min_h(px(super::tokens::MENU_ROW_HEIGHT))
        .when(reason.is_some(), |v| v.py_1())
        .rounded(px(super::tokens::RADIUS_SMALL))
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
        .when(enabled, |v| {
            v.cursor_pointer().hover(move |s| s.bg(p.placeholder_bg))
        })
        // Chosen by keyboard: a list that scrolls cuts the ring's sides.
        .focus_visible(move |s| s.bg(p.placeholder_bg))
        .child(
            div()
                .w(px(super::tokens::ICON))
                .flex_shrink_0()
                .opacity(fade)
                .when_some(lead, |v, lead| {
                    v.child(
                        gpui::svg()
                            .data(lead.data())
                            .size(px(super::tokens::ICON))
                            .text_color(ink),
                    )
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().truncate().opacity(fade).child(label))
                .when_some(reason, |v, reason| {
                    v.child(
                        div()
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                            .text_color(p.header_muted)
                            .child(reason),
                    )
                }),
        )
        .when_some(shortcut, |v, s| {
            v.child(
                div()
                    .pl_4()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(p.header_muted)
                    .opacity(fade)
                    .child(s),
            )
        })
}

/// A thin divider between menu groups.
pub fn menu_divider(theme: Theme) -> gpui::Div {
    div()
        .my_1()
        .h(px(super::tokens::RULE))
        .mx_2()
        .bg(theme.pdf_style().border)
}
