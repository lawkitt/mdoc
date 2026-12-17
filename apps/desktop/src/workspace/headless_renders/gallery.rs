//! The kit's gallery (#1423): every component of `ui/` in every state it
//! has (at rest, selected, disabled, destructive), on a stage window of the
//! usual size. Nothing in it is wired: it shows the look only.
use super::{Driver, HEIGHT, Result, WIDTH};
use crate::ui::{self, Check, Icon, Tone, style::Theme, text_field::SearchInput, tokens};
use gpui::{AnyElement, Entity, Render, Window, div, prelude::*, px, size};
use std::{cell::Cell, rc::Rc};

/// The gallery as a window's root.
pub(super) struct Gallery {
    theme: Rc<Cell<Theme>>,
    /// Holds the keyboard, so the Tab walk has a place to start.
    focus: gpui::FocusHandle,
    empty: Entity<SearchInput>,
    filled: Entity<SearchInput>,
}

/// A row of the gallery: its name, then its components side by side.
fn row(name: &'static str, theme: Theme, items: Vec<AnyElement>) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .min_h(px(tokens::MENU_ROW_HEIGHT + 4.))
        .child(
            div()
                .w(px(88.))
                .flex_shrink_0()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                .text_color(theme.palette().secondary)
                .child(name),
        )
        .children(items)
}

fn disabled(element: impl IntoElement) -> AnyElement {
    div()
        .opacity(tokens::DISABLED_OPACITY)
        .child(element)
        .into_any_element()
}

/// A labelled column of the surfaces' row.
fn column(name: &'static str, theme: Theme, surface: impl IntoElement) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap_2()
        .child(
            div()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                .text_color(theme.palette().secondary)
                .child(name),
        )
        .child(surface)
}

impl Gallery {
    fn buttons(theme: Theme) -> gpui::Div {
        row(
            "Buttons",
            theme,
            vec![
                ui::filled_button("g-filled", "Copy for AI", theme, true)
                    .child(ui::key_hint("⌘↩"))
                    .into_any_element(),
                ui::filled_button("g-filled-off", "Copy for AI", theme, false).into_any_element(),
                ui::primary_button("g-primary", "Find names", theme, true).into_any_element(),
                ui::action_control("g-action", "Move…", theme, true, false).into_any_element(),
                ui::action_control("g-action-off", "Move…", theme, false, false).into_any_element(),
                ui::destructive_button("g-destructive", "Delete", theme, true).into_any_element(),
                ui::destructive_button("g-destructive-off", "Delete", theme, false)
                    .into_any_element(),
                ui::link_button("g-link", "Details", theme, true).into_any_element(),
                ui::link_button("g-link-off", "Details", theme, false).into_any_element(),
            ],
        )
    }

    fn quiet(theme: Theme) -> gpui::Div {
        let p = theme.palette();
        let (split, more) = ui::split_button(
            ui::control("g-split-main", "Replace", theme, true),
            "g-split-more",
            "More",
            false,
            theme,
        );
        row(
            "Quiet",
            theme,
            vec![
                ui::control("g-ghost", "Rescan", theme, true).into_any_element(),
                ui::control("g-ghost-selected", "Rescan", theme, true)
                    .bg(p.over(p.ground, p.selected))
                    .into_any_element(),
                ui::control("g-ghost-off", "Rescan", theme, false).into_any_element(),
                ui::destructive(
                    ui::control("g-ghost-destructive", "Delete", theme, true),
                    theme,
                )
                .into_any_element(),
                ui::header_icon_untipped("g-icon", "Sidebar", Icon::Sidebar, theme, false)
                    .into_any_element(),
                ui::header_icon_untipped("g-icon-on", "Sidebar", Icon::Sidebar, theme, true)
                    .into_any_element(),
                disabled(ui::header_icon_untipped(
                    "g-icon-off",
                    "Sidebar",
                    Icon::Sidebar,
                    theme,
                    false,
                )),
                split.child(more).into_any_element(),
                ui::floating_button(
                    "g-floating",
                    "Back to text",
                    Icon::Reply,
                    "Back",
                    theme,
                    true,
                )
                .into_any_element(),
            ],
        )
    }

    fn choices(theme: Theme, cx: &gpui::App) -> gpui::Div {
        row(
            "Choices",
            theme,
            vec![
                ui::segmented("g-segmented", "View", theme)
                    .child(ui::segment("Text", true, theme))
                    .child(ui::segment("Original", false, theme))
                    .child(ui::segment("For AI", false, theme))
                    .into_any_element(),
                div()
                    .flex()
                    .gap_3()
                    .child(ui::text_tab("g-tab-on", "Review", true, theme))
                    .child(ui::text_tab("g-tab", "Share", false, theme))
                    .into_any_element(),
                ui::switch(true, theme, cx).into_any_element(),
                ui::switch(false, theme, cx).into_any_element(),
                disabled(ui::switch(true, theme, cx)),
                ui::checkbox(Check::On, theme).into_any_element(),
                ui::checkbox(Check::Off, theme).into_any_element(),
                ui::checkbox(Check::Mixed, theme).into_any_element(),
                disabled(ui::checkbox(Check::On, theme)),
                ui::radio(true, theme).into_any_element(),
                ui::radio(false, theme).into_any_element(),
            ],
        )
    }

    fn marks(theme: Theme) -> gpui::Div {
        let chips = tokens::Family::ALL
            .into_iter()
            .enumerate()
            .map(|(i, family)| {
                ui::toggle_chip(
                    ui::control(("g-chip", i), "", theme, true),
                    format!("{family:?}"),
                    family.color(theme),
                    i % 2 == 0,
                    theme,
                )
                .into_any_element()
            });
        let mut items = vec![
            ui::badge("2 new", Tone::Neutral, theme).into_any_element(),
            ui::badge("Needs review", Tone::Review, theme).into_any_element(),
            ui::count_badge("3", Tone::Neutral, theme).into_any_element(),
            ui::count_badge("3", Tone::Review, theme).into_any_element(),
        ];
        items.extend(chips);
        row("Marks", theme, items).flex_wrap()
    }

    fn fields(&self, theme: Theme) -> gpui::Div {
        row(
            "Fields",
            theme,
            vec![
                ui::field("g-field", theme)
                    .w(px(220.))
                    .child(self.empty.clone())
                    .into_any_element(),
                ui::field("g-field-filled", theme)
                    .w(px(220.))
                    .child(self.filled.clone())
                    .into_any_element(),
                disabled(
                    ui::field("g-field-off", theme)
                        .w(px(220.))
                        .text_color(theme.palette().secondary)
                        .child("0.5"),
                ),
            ],
        )
    }

    fn surfaces(theme: Theme) -> gpui::Div {
        let p = theme.palette();
        let card = ui::state_card("g-card", theme)
            .w(px(250.))
            .child(ui::card_title("No document open"))
            .child(ui::card_text("Open a document to find its names.", theme))
            .child(ui::card_actions().child(ui::primary_button(
                "g-card-open",
                "Open…",
                theme,
                true,
            )));
        let menu = ui::panel("g-menu", theme)
            .w(px(230.))
            .p_1()
            .flex()
            .flex_col()
            .child(ui::menu_row(
                "g-menu-save",
                "Save",
                Some("⌘S".into()),
                None,
                theme,
                true,
            ))
            .child(ui::menu_row(
                "g-menu-spelling",
                "Spelling",
                None,
                Some(true),
                theme,
                true,
            ))
            .child(ui::menu_row_because(
                "g-menu-paste",
                "Paste AI reply",
                None,
                None,
                theme,
                false,
                Some("Find names first.".into()),
            ))
            .child(ui::menu_divider(theme))
            .child(ui::destructive(
                ui::menu_row("g-menu-delete", "Delete…", None, None, theme, true),
                theme,
            ));
        let dialog = ui::panel("g-dialog", theme)
            .w(px(300.))
            .p_6()
            .flex()
            .flex_col()
            .gap_2()
            .child(ui::card_title("Delete “Meeting notes”?"))
            .child(ui::card_text("Its names and notes go with it.", theme))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .pt_2()
                    .child(
                        ui::action_control("g-dialog-cancel", "Cancel", theme, true, false)
                            .h(px(tokens::CONTROL_HEIGHT))
                            .flex()
                            .items_center(),
                    )
                    .child(ui::destructive_button(
                        "g-dialog-delete",
                        "Delete",
                        theme,
                        true,
                    )),
            );
        let toast = ui::toast("g-toast", theme)
            .child("Moved to “Public fixture”.")
            .child(ui::control("g-toast-undo", "Undo", theme, true))
            .child(ui::control("g-toast-close", "×", theme, true).text_color(p.secondary));
        div()
            .flex()
            .items_start()
            .gap_4()
            .child(column("Card", theme, card))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(column("Menu", theme, menu))
                    .child(column("Toast", theme, toast)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(column("Dialog", theme, dialog))
                    .child(column(
                        "Tooltip",
                        theme,
                        div().child(ui::style::tip_body("Show the sidebar".into(), theme)),
                    )),
            )
    }
}

impl Render for Gallery {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let theme = self.theme.get();
        let p = theme.palette();
        div()
            .id("kit-gallery")
            .track_focus(&self.focus)
            .key_context("KitGallery")
            .size_full()
            .bg(p.ground)
            .text_color(p.text)
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
            .p_6()
            .flex()
            .flex_col()
            .gap_2()
            .child(Self::buttons(theme))
            .child(Self::quiet(theme))
            .child(Self::choices(theme, cx))
            .child(Self::marks(theme))
            .child(self.fields(theme))
            .child(div().h(px(8.)))
            .child(Self::surfaces(theme))
    }
}

pub(super) fn scenes(d: &mut Driver) -> Result<()> {
    let theme = d.change(|w, _, _| w.theme_cell())?;
    let window =
        d.cx.open_window(size(px(WIDTH), px(HEIGHT)), |window, cx| {
            let empty = cx.new(|cx| SearchInput::new(cx).with_placeholder("Find a name or alias"));
            let filled = cx.new(|cx| {
                let mut input = SearchInput::new(cx);
                input.set_value("PERSON_1".into(), cx);
                input
            });
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            cx.new(|_| Gallery {
                theme,
                focus,
                empty,
                filled,
            })
        })
        .map_err(|e| e.to_string())?;
    let workspace_window = d.window;
    d.window = window.into();
    let result = d.capture("kit-gallery");
    d.cx.update_window(d.window, |_, window, _| window.remove_window())
        .map_err(|e| e.to_string())?;
    d.window = workspace_window;
    result
}
