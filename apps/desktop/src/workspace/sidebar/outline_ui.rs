//! Library | Outline: the sidebar shows the Vault or the active document's
//! headings, chosen per document. The outline follows the caret and a row
//! moves the text to its heading.
use super::text;
use crate::ui;
use crate::workspace::Workspace;
use gpui::{AnyElement, Context, Window, div, prelude::*, px};

impl Workspace {
    /// The document the outline would be of: the one shown, not Home.
    fn outline_view(&self, cx: &gpui::App) -> Option<gpui::Entity<crate::document::DocumentView>> {
        if self.showing_overview(cx) || self.reply_page.is_some() || self.project_ui.page.is_some()
        {
            return None;
        }
        self.active_view().filter(|view| {
            let view = view.read(cx);
            !view.lifecycle.source_only() && !view.lifecycle.unavailable()
        })
    }

    /// Whether the sidebar shows the outline in place of the Library.
    pub(in crate::workspace) fn outline_shown(&self, cx: &gpui::App) -> bool {
        self.outline_view(cx)
            .is_some_and(|view| view.read(cx).outline)
    }

    /// The Library | Outline choice, while a document is shown.
    pub(in crate::workspace) fn outline_switch(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let view = self.outline_view(cx)?;
        let theme = self.window.theme.get();
        let outline = view.read(cx).outline;
        let choose = move |shown: bool| {
            let view = view.clone();
            move |_: &mut Self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                view.update(cx, |view, cx| {
                    view.outline = shown;
                    cx.notify();
                });
            }
        };
        // Two quiet text tabs, not another pill.
        Some(
            ui::text_tabs("library-outline", text::LIBRARY_OR_OUTLINE, theme)
                .mx_4()
                .mb_2()
                .child(
                    ui::text_tab(
                        text::LIBRARY,
                        crate::i18n::t(text::LIBRARY),
                        !outline,
                        theme,
                    )
                    .on_click(cx.listener(choose(false))),
                )
                .child(
                    ui::text_tab(text::OUTLINE, crate::i18n::t(text::OUTLINE), outline, theme)
                        .on_click(cx.listener(choose(true))),
                )
                .into_any_element(),
        )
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
        let list = div()
            .id("sidebar-outline")
            .role(gpui::Role::Tree)
            .aria_label(crate::i18n::t(text::OUTLINE))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_2()
            .pb_1()
            .flex()
            .flex_col()
            .gap(px(1.));
        if headings.is_empty() {
            return list
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
                        .text_color(p.header_muted)
                        .child(crate::i18n::t(text::NO_HEADINGS)),
                )
                .into_any_element();
        }
        list.children(headings.into_iter().enumerate().map(|(i, heading)| {
            let selected = current == Some(i);
            let depth = f32::from(heading.level.saturating_sub(top));
            // The caret lands on the title, past its hidden `## `.
            let offset = heading.offset + usize::from(heading.level) + 1;
            let row = ui::focus_ring(("outline-row", i), theme)
                .role(gpui::Role::TreeItem)
                .aria_label(heading.title.clone())
                .key_context("UiControl")
                .tab_index(0);
            ui::list_row(row, selected, theme)
                .pl(px(8. + 12. * depth))
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
                .text_color(if selected || depth == 0. {
                    p.header_fg
                } else {
                    p.header_muted
                })
                .when(selected, |v| v.font_weight(gpui::FontWeight::MEDIUM))
                .child(div().flex_1().min_w_0().truncate().child(heading.title))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.go_to_heading(offset, window, cx)),
                )
        }))
        .into_any_element()
    }

    /// Move the text to a heading: the editor shown, its caret there.
    pub(in crate::workspace) fn go_to_heading(
        &mut self,
        offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = self.active_view() {
            view.update(cx, |view, cx| {
                if view.compare.is_some() {
                    view.close_compare(window, cx);
                }
                view.leave_original(window, cx);
                view.editor
                    .update(cx, |editor, cx| editor.reveal_offset(offset, cx));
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
