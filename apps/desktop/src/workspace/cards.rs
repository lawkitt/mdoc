//! The cards Home and the Project page share (#1434, #1435): a document's
//! card, its review status, and the ⋯ that opens an object's menu, so the
//! library looks the same wherever it is drawn.

use crate::ui;
use crate::workspace::Workspace;
use crate::workspace::object_menu::MenuOf;
use crate::workspace::projects::text;
use gpui::{AnyElement, Context, FocusHandle, SharedString, Window, div, prelude::*, px};
use mdoc_store::document_id::VaultId;
use mdoc_vault::DocumentSummary;
use std::{cell::RefCell, collections::HashMap};

/// The library's one column, on Home and a Project's page alike.
pub(in crate::workspace) const LIBRARY_WIDTH: f32 = 880.;
/// A card's title line; it keeps two.
pub(in crate::workspace) const CARD_TITLE_LINE: f32 = 19.;

/// How many card columns `width` points hold: cards of about 250 points,
/// one to three.
pub(in crate::workspace) fn grid_columns(width: f32) -> u16 {
    (((width + 12.) / 260.).floor() as u16).clamp(1, 3)
}

/// Where a page keeps its controls' focus, by id, and its scroll, which a
/// focused card scrolls into view.
pub(in crate::workspace) struct Controls<'a> {
    pub(in crate::workspace) focus: &'a RefCell<HashMap<String, FocusHandle>>,
    pub(in crate::workspace) scroll: gpui::ScrollHandle,
}

impl Controls<'_> {
    /// The focus of control `id`, kept across frames.
    pub(in crate::workspace) fn focus_of(&self, id: &str, cx: &mut gpui::App) -> FocusHandle {
        (self.focus.borrow_mut())
            .entry(id.to_string())
            .or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
            .clone()
    }
}

/// A document as a card draws it. Its controls' ids start with `prefix`
/// and end with `index`: `project-document-3`, `project-document-menu-3`.
pub(in crate::workspace) struct DocumentCard<'a> {
    pub(in crate::workspace) prefix: &'static str,
    pub(in crate::workspace) index: usize,
    pub(in crate::workspace) document: VaultId,
    pub(in crate::workspace) summary: &'a DocumentSummary,
    pub(in crate::workspace) needs_review: bool,
    /// The day it last changed: "Today", "27 Nov".
    pub(in crate::workspace) day: String,
}

impl Workspace {
    /// Whether `of`'s menu, or the move menu it opened, is open: its card
    /// shows chosen.
    pub(in crate::workspace) fn menu_on(&self, of: &MenuOf) -> bool {
        let moving = (self.sidebar_controls.document_menu.as_ref())
            .is_some_and(|(document, _)| *of == MenuOf::Document(document.clone()));
        moving || self.object_menu.as_ref().is_some_and(|menu| &menu.of == of)
    }

    /// A ⋯ for the menu of `of`, a focusable icon. In `row`, it is quiet
    /// until the pointer or focus reaches it, or its menu opens.
    pub(in crate::workspace) fn object_more(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        of: MenuOf,
        row: Option<SharedString>,
        controls: &Controls,
        cx: &mut Context<Self>,
    ) -> ui::Control {
        let id = id.into();
        let focus = controls.focus_of(&id, cx);
        let open = self.object_menu.as_ref().is_some_and(|menu| menu.of == of);
        // Its menu hangs from its right edge, as the document's ⋯ does.
        let bounds = std::rc::Rc::new(std::cell::Cell::new(gpui::Bounds::default()));
        let drawn = bounds.clone();
        ui::reveal_focus(
            ui::header_menu_icon(
                id.clone(),
                label,
                ui::Icon::More,
                self.window.theme.get(),
                open,
            )
            .track_focus(&focus)
            .when(cfg!(test), |v| v.debug_selector(move || id.to_string()))
            .when_some(row.filter(|_| !open), |v, row| {
                v.opacity(0.75)
                    .group_hover(row, |v| v.opacity(1.))
                    .focus(|v| v.opacity(1.))
            })
            .child(
                gpui::canvas(move |b, _, _| drawn.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .on_click(cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                cx.stop_propagation();
                let b = bounds.get();
                let at = gpui::point(b.right(), b.bottom());
                this.open_object_menu(of.clone(), at, true, window, cx)
            })),
            focus,
            controls.scroll.clone(),
        )
    }

    /// A review status: an amber dot and "Needs review", or a muted
    /// "Reviewed". In a column, `slot` keeps the dot's place for both.
    pub(in crate::workspace) fn review_status(&self, needs_review: bool, slot: bool) -> gpui::Div {
        self.status_line(
            needs_review.then_some(crate::i18n::t(text::NEEDS_REVIEW)),
            crate::i18n::t(text::REVIEWED),
            slot,
        )
    }

    /// A status in the card's bottom row: `alert` beside an amber dot, or
    /// else `calm`, muted.
    pub(in crate::workspace) fn status_line(
        &self,
        alert: Option<&str>,
        calm: &str,
        slot: bool,
    ) -> gpui::Div {
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let row = div()
            .flex()
            .items_center()
            .gap_1p5()
            .flex_shrink_0()
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL));
        let dot = div()
            .flex_shrink_0()
            .size(px(crate::ui::tokens::NOTICE_DOT))
            .rounded_full();
        match alert {
            Some(alert) => row
                .text_color(p.header_fg)
                .child(dot.bg(theme.proposed()))
                .child(alert.to_string()),
            None => row
                .text_color(p.header_muted)
                .when(slot, |v| v.child(dot))
                .child(calm.to_string()),
        }
    }

    /// The frame every library card has: bordered, a pointer and a hover,
    /// marked while its menu is open, focus scrolling it into view.
    pub(in crate::workspace) fn card_frame(
        &self,
        id: SharedString,
        label: String,
        tooltip: SharedString,
        of: MenuOf,
        focus: &FocusHandle,
    ) -> ui::Control {
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let target = self.menu_on(&of);
        let selector = id.clone();
        ui::focus_ring(id.clone(), theme)
            .when(cfg!(test), move |v| {
                v.debug_selector(move || selector.to_string())
            })
            .group(SharedString::from(format!("{id}-row")))
            .role(gpui::Role::Button)
            .aria_label(label)
            .key_context("UiControl")
            .track_focus(focus)
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded(px(crate::ui::tokens::RADIUS_CONTROL))
            .border_1()
            .border_color(p.border)
            .cursor_pointer()
            .hover(move |s| s.bg(p.placeholder_bg))
            .when(target, |v| v.bg(p.placeholder_bg))
            .tooltip(ui::style::tooltip(tooltip.to_string(), theme))
    }

    /// A card's title: two lines at most, the same height with one.
    pub(in crate::workspace) fn card_title(&self, title: impl Into<SharedString>) -> gpui::Div {
        let p = self.window.theme.get().pdf_style();
        div()
            .h(px(2. * CARD_TITLE_LINE))
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_LEAD))
            .line_height(px(CARD_TITLE_LINE))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(p.header_fg)
            .line_clamp(2)
            .text_ellipsis()
            .child(title.into())
    }

    /// A card's bottom row: `status` on the left, `day` on the right.
    pub(in crate::workspace) fn card_foot(&self, status: gpui::Div, day: String) -> gpui::Div {
        let p = self.window.theme.get().pdf_style();
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(status)
            .child(div().flex_1())
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(p.header_muted)
                    .child(day),
            )
    }

    /// A document as a card: its type and ⋯ over a two-line title, its
    /// status and day along the bottom. A click runs `open`.
    pub(in crate::workspace) fn document_card(
        &self,
        card: DocumentCard,
        controls: &Controls,
        open: impl Fn(&mut Self, VaultId, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let (prefix, index) = (card.prefix, card.index);
        let id = SharedString::from(format!("{prefix}-{index}"));
        let of = MenuOf::Document(card.document.clone());
        let focus = controls.focus_of(&id, cx);
        let title = card.summary.title.clone();
        let kind = crate::workspace::sidebar::tree_ui::kind_word(card.summary);
        let label = if crate::i18n::Language::active() == Default::default() {
            text::card_label(&title, kind, card.needs_review, &card.day)
        } else {
            let status = crate::i18n::t(if card.needs_review {
                text::NEEDS_REVIEW
            } else {
                text::REVIEWED
            });
            crate::i18n::phrase(
                "{title}, {kind}, {status}, changed {day}",
                &[
                    ("title", &title),
                    ("kind", &kind),
                    ("status", &status),
                    ("day", &card.day),
                ],
            )
        };
        let (document, menu_of) = (card.document.clone(), of.clone());
        let row = SharedString::from(format!("{id}-row"));
        ui::reveal_focus(
            self.card_frame(id, label, title.clone().into(), of.clone(), &focus)
                .on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                        window.prevent_default();
                        this.open_card_menu(menu_of.clone(), event.position, window, cx);
                    }),
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| {
                        open(this, document.clone(), window, cx)
                    }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .h(px(crate::ui::tokens::ROW_BUTTON))
                        .child(crate::workspace::sidebar::tree_ui::kind_icon(
                            SharedString::from(format!("{prefix}-kind-{index}")),
                            crate::workspace::sidebar::tree_ui::kind_label(card.summary),
                            theme,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                                .text_color(p.header_muted)
                                .child(kind),
                        )
                        .child(
                            self.object_more(
                                format!("{prefix}-menu-{index}"),
                                crate::i18n::phrase("Actions for “{title}”", &[("title", &title)]),
                                of,
                                Some(row),
                                controls,
                                cx,
                            )
                            .flex_shrink_0(),
                        ),
                )
                .child(self.card_title(title))
                .child(self.card_foot(self.review_status(card.needs_review, false), card.day)),
            focus,
            controls.scroll.clone(),
        )
        .into_any_element()
    }
}
