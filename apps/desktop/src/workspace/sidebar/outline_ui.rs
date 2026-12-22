//! The sidebar shows the Library or the active document's
//! headings, chosen per document. The outline follows the caret and a row
//! moves the text to its heading.
use super::state::Reveal;
use super::text;
use crate::ui;
use crate::workspace::Workspace;
use gpui::{AnyElement, Context, Window, div, prelude::*, px};

/// A single Tab stop moves between headings without moving the caret.
/// On re-entry it follows the caret again, including after a document switch.
pub(in crate::workspace) struct OutlineFocus {
    pub(in crate::workspace) target: gpui::FocusHandle,
    cursor: Option<usize>,
    scroll: gpui::ScrollHandle,
}

impl OutlineFocus {
    pub(in crate::workspace) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let target = cx.focus_handle().tab_stop(true);
        cx.on_blur(&target, window, |this, _, cx| {
            this.outline_focus.cursor = None;
            cx.notify();
        })
        .detach();
        Self {
            target,
            cursor: None,
            scroll: gpui::ScrollHandle::new(),
        }
    }
}

impl Workspace {
    pub(in crate::workspace) fn outline_view(
        &self,
        cx: &gpui::App,
    ) -> Option<gpui::Entity<crate::document::DocumentView>> {
        if self.showing_overview(cx) || self.settings.read(cx).open || self.welcome.is_some() {
            return None;
        }
        self.active_view()
            .filter(|view| view.read(cx).can_outline())
    }

    pub(in crate::workspace) fn outline_shown(&self, cx: &gpui::App) -> bool {
        self.outline_view(cx).is_some_and(|view| {
            self.sidebar.temporary_outline() || (self.sidebar.visible() && view.read(cx).outline)
        })
    }

    pub(in crate::workspace) fn remember_outline(&self, outline: bool, cx: &mut Context<Self>) {
        if let Some(view) = self.outline_view(cx)
            && view.read(cx).outline != outline
        {
            view.update(cx, |view, cx| {
                view.outline = outline;
                cx.notify();
            });
        }
    }

    pub(in crate::workspace) fn toggle_outline(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.outline_view(cx).is_none() || self.modal_open(cx) || window.has_active_prompt() {
            return;
        }
        self.leave_focus_for_sidebar(window, cx);
        self.choose_sidebar(!self.outline_shown(cx), window, cx);
    }

    pub(super) fn leave_focus_for_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sidebar.focus() {
            self.toggle_focus(window, cx);
            self.fold_panes(window, cx);
        }
    }

    /// Only a permanent panel changes the document's saved choice.
    pub(super) fn choose_sidebar(
        &mut self,
        show: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sidebar.visible() {
            if self.outline_shown(cx) != show {
                self.remember_outline(show, cx);
                self.checkpoint(window, cx);
            }
        } else {
            self.remember_sidebar_return(window, cx);
            self.sidebar.reveal(if show {
                Reveal::Outline
            } else {
                Reveal::Navigation
            });
        }
        if show {
            window.focus(&self.outline_focus.target, cx);
            cx.notify();
        } else {
            self.focus_library(window, cx);
        }
    }

    /// The active document's headings, the one the caret is under marked.
    /// A lone top heading is the title: its sections stand at the top.
    pub(in crate::workspace) fn outline_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.window.theme.get();
        let p = theme.sidebar_palette();
        let (mut headings, caret) = self.outline_view(cx).map_or((Vec::new(), 0), |view| {
            let editor = view.read(cx).editor.read(cx);
            (
                mdoc_editor::headings(editor.text()),
                editor.selection().start,
            )
        });
        let titled = headings.first().is_some_and(|h| h.level == 1)
            && headings.iter().filter(|h| h.level == 1).count() == 1;
        if titled && headings.len() > 1 {
            headings.remove(0);
        }
        let top = headings.iter().map(|h| h.level).min().unwrap_or(1);
        let current = headings.iter().rposition(|h| h.offset <= caret);
        let focus = &self.outline_focus;
        let last = headings.len().saturating_sub(1);
        let stop = focus.cursor.or(current).unwrap_or(0).min(last);
        let library = ui::control("outline-library", "", theme, true)
            .aria_label(crate::i18n::t(text::BACK_TO_LIBRARY))
            .flex()
            .items_center()
            .gap_2()
            .mx_2()
            .mb_1()
            .child(
                gpui::svg()
                    .data(ui::Icon::ChevronRight.data())
                    .with_transformation(gpui::Transformation::rotate(gpui::radians(
                        std::f32::consts::PI,
                    )))
                    .size(px(ui::tokens::ICON))
                    .text_color(p.header_muted),
            )
            .child(crate::i18n::t(text::LIBRARY))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_outline(window, cx)));
        let panel = div().flex_1().min_h_0().flex().flex_col().child(library);
        if headings.is_empty() {
            let empty = crate::i18n::t(text::NO_HEADINGS);
            return panel
                .child(
                    ui::focus_ring("outline-empty", theme)
                        .track_focus(&focus.target)
                        .key_context("UiControl")
                        .role(gpui::Role::Label)
                        .aria_label(empty)
                        .mx_2()
                        .px_2()
                        .py_1()
                        .text_color(p.header_muted)
                        .child(empty),
                )
                .into_any_element();
        }
        let list = div()
            .id("sidebar-outline")
            .role(gpui::Role::Tree)
            .aria_label(crate::i18n::t(crate::commands::table::OUTLINE.label))
            .track_scroll(&focus.scroll)
            .on_action(cx.listener(move |this, _: &ui::SidebarPrevious, _, cx| {
                this.outline_focus.cursor = Some(stop.saturating_sub(1));
                cx.notify();
            }))
            .on_action(cx.listener(move |this, _: &ui::SidebarNext, _, cx| {
                this.outline_focus.cursor = Some((stop + 1).min(last));
                cx.notify();
            }))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_2()
            .py_1()
            .flex()
            .flex_col()
            .gap(px(1.));
        panel
            .child(
                list.children(headings.into_iter().enumerate().map(|(i, heading)| {
                    let selected = current == Some(i);
                    let depth = heading.level - top;
                    let offset = heading.offset;
                    let row = ui::focus_ring(("outline-row", i), theme)
                        .role(gpui::Role::TreeItem)
                        .aria_selected(selected)
                        .aria_level(usize::from(depth) + 1)
                        .aria_label(heading.title.clone())
                        .tooltip(crate::ui::style::tooltip(heading.title.clone(), theme))
                        .key_context("UiControl OutlineRow")
                        .when(i == stop, |row| {
                            ui::reveal_focus(
                                row.track_focus(&focus.target),
                                focus.target.clone(),
                                focus.scroll.clone(),
                            )
                        });
                    ui::navigation_row(row, selected, theme)
                        .pl(px(8. + 16. * f32::from(depth)))
                        .text_color(if selected || depth == 0 {
                            p.header_fg
                        } else {
                            p.header_muted
                        })
                        .child(ui::NavigationLabel(
                            heading.title,
                            (i == stop).then(|| focus.target.clone()),
                        ))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.go_to_heading(offset, window, cx)
                        }))
                })),
            )
            .into_any_element()
    }

    /// Move the text to a heading: the editor shown, its caret there.
    pub(in crate::workspace) fn go_to_heading(
        &mut self,
        offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sidebar.dismiss();
        if let Some(view) = self.active_view() {
            view.update(cx, |view, cx| {
                if view.compare.is_some() {
                    view.close_compare(window, cx);
                }
                view.leave_original(window, cx);
                view.editor.update(cx, |editor, cx| {
                    // Both the palette and Outline have the line start. Skip
                    // indentation, hidden ATX markers and their whitespace.
                    let text = editor.text();
                    if let Some(line) = text.get(offset..) {
                        let title = line
                            .trim_start_matches(' ')
                            .trim_start_matches('#')
                            .trim_start();
                        editor.reveal_offset(text.len() - title.len(), cx);
                    }
                });
                cx.notify();
            });
        }
        self.focus_active(window, cx);
    }

    /// Focus: the sidebar and the side panel step aside for the text, the
    /// header and the reading position stay; again, they come back.
    pub(in crate::workspace) fn toggle_focus(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entering = !self.sidebar.focus();
        if entering
            && self.outline_shown(cx)
            && self.focus_regions.sidebar().contains_focused(window, cx)
        {
            self.focus_active(window, cx);
        }
        let view = self.active_view();
        let panel_open = view
            .as_ref()
            .is_some_and(|view| view.read(cx).replacements_open());
        let closing = (entering && panel_open)
            .then(|| view.as_ref().map(|v| v.downgrade()))
            .flatten();
        let closes = closing.is_some();
        let reopen = self.sidebar.set_focus(entering, closing);
        if let Some(view) = view.filter(|_| closes) {
            view.update(cx, |view, cx| view.set_panel_open(false, window, cx));
        }
        // Ending Focus opens again only the panel it closed, unless a
        // comparison opened meanwhile needs its room.
        if let Some(view) = reopen.and_then(|v| v.upgrade())
            && (view.read(cx).pair().is_none() || view.read(cx).panel_fits_pair(window))
        {
            view.update(cx, |view, cx| view.set_panel_open(true, window, cx));
        }
        cx.notify();
    }
}
