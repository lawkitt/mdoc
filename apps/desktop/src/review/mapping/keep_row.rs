//! The list's question before a name is kept in several places: two lines
//! under the name, so the eye stays on the list.
use super::{Leaves, PanelCursor, panel::PanelItem, panel_rows::MENTION_INSET};
use crate::i18n::t;
use crate::review::view::counted;
use crate::{
    document::DocumentView,
    review::{shown::Place, text},
    ui,
};
use gpui::{AnyElement, App, Context, SharedString, Window, div, prelude::*, px};

const CANCEL: &str = "list-keep-cancel";
const KEEP: &str = "list-keep-all";

/// A name the list asks about, and the state it was asked in: any change
/// since takes the question back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ListKeep {
    pub(super) name: u64,
    pub(super) leaves: Leaves,
    revision: (u64, u64),
}

impl DocumentView {
    /// The question the list shows now.
    pub(super) fn list_keep(&self, cx: &App) -> Option<ListKeep> {
        let revision = (self.pii.shown.revision, self.editor.read(cx).revision());
        (self.pii.mapping.list_keep).filter(|ask| ask.revision == revision)
    }

    /// Untick a name in the list: at once for one place; for several, the
    /// list first says the AI copy will show it in all of them, with Cancel
    /// focused, as the card does.
    pub(super) fn untick_asking(&mut self, name: u64, window: &mut Window, cx: &mut Context<Self>) {
        // Nothing is kept in a Project (#1429), nor while a scan runs.
        if self.pii.scanning() || !self.can_copy_markdown() || self.project.link().is_some() {
            return;
        }
        let Some(choice) = self.to_keep(name) else {
            return;
        };
        let leaves = self.leaves(choice, false);
        if leaves.places < 2 {
            self.untick(name, cx);
            return;
        }
        self.pii.mapping.list_keep = Some(ListKeep {
            name,
            leaves,
            revision: (self.pii.shown.revision, self.editor.read(cx).revision()),
        });
        self.pii.mapping.cursor = Some(PanelCursor::Header(name));
        window.focus(&self.pii.popup_control_focus(CANCEL, cx), cx);
        if let Some(answers) = self.keep_answers_at(cx) {
            (self.pii.mapping.list_scroll).scroll_to_item(answers, gpui::ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    /// Cancel, or Esc: the keys go back to the name, still ticked.
    pub(super) fn close_list_keep(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.pii.mapping.list_keep.take().is_none() {
            return false;
        }
        window.focus(&self.pii.mapping.focus, cx);
        cx.notify();
        true
    }

    fn confirm_list_keep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = self.list_keep(cx);
        self.pii.mapping.landing = Some(self.cursor_place(cx));
        if self.close_list_keep(window, cx)
            && let Some(ask) = asked
        {
            self.untick(ask.name, cx);
        }
    }

    /// The question's buttons in the list, while it still holds.
    fn keep_answers_at(&self, cx: &App) -> Option<usize> {
        (self.replacement_entries(cx).iter())
            .position(|(_, item)| matches!(item, PanelItem::KeepAnswers(_)))
    }

    /// Whether the list draws the row: only then can a button in it have
    /// the keys.
    fn row_drawn(&self, index: usize) -> bool {
        let state = self.pii.mapping.list_scroll.0.borrow();
        if state.deferred_scroll_to_item.is_some() {
            return true;
        }
        let height = px(super::panel::ROW_HEIGHT);
        let top = height * index as f32 + state.base_handle.offset().y;
        top + height > px(0.) && top < state.base_handle.bounds().size.height
    }

    /// Withdraw the question once the keys have left its buttons, and take
    /// them back to the list when the buttons go instead: an undo answered
    /// it, or it scrolled away. Called while rendering.
    pub(super) fn withdraw_list_keep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pii.mapping.list_keep.is_none() {
            return;
        }
        let keys = [CANCEL, KEEP]
            .iter()
            .any(|id| self.pii.popup_control_focus(*id, cx).is_focused(window));
        if !keys {
            self.pii.mapping.list_keep = None;
        } else if !self
            .keep_answers_at(cx)
            .is_some_and(|at| self.row_drawn(at))
        {
            self.close_list_keep(window, cx);
        }
    }

    fn keep_line(&self, index: usize) -> gpui::Stateful<gpui::Div> {
        div()
            .id(SharedString::from(format!("replacement-entry-{index}")))
            .w_full()
            .h(px(super::panel::ROW_HEIGHT))
            .pl(px(MENTION_INSET))
            .pr_3()
            .flex()
            .items_center()
            .gap_3()
            .text_size(ui::tokens::text(ui::tokens::TEXT_SMALL))
    }

    pub(super) fn keep_question_row(&self, index: usize, name: u64, leaves: Leaves) -> AnyElement {
        let place = (self.to_keep(name)).and_then(|choice| self.pii.shown.at(choice.at));
        let words = place.map(Place::label).unwrap_or_default();
        self.keep_line(index)
            .text_color(self.theme.get().pdf_style().header_fg)
            .child((div().min_w_0().truncate()).child(text::keep_question(&words, leaves)))
            .into_any_element()
    }

    pub(super) fn keep_answers_row(
        &self,
        index: usize,
        leaves: Leaves,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.get();
        let small = ui::tokens::text(ui::tokens::TEXT_SMALL);
        self.keep_line(index)
            .child(
                self.fixed_control(CANCEL, t(ui::text::CANCEL), true, cx)
                    .text_size(small)
                    .px_2()
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_list_keep(window, cx);
                    })),
            )
            .child(
                self.fixed_control(KEEP, text::keep_answer(leaves), true, cx)
                    .aria_label(counted(
                        "Keep as written in {n} places",
                        leaves.places,
                        text::keep_in,
                    ))
                    .text_size(small)
                    .px_2()
                    .border_1()
                    .border_color(theme.pdf_style().border)
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.confirm_list_keep(window, cx)
                    })),
            )
            .into_any_element()
    }
}
