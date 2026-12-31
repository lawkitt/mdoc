//! The list's question before a name is kept in several places: two lines
//! under the name, so the eye stays on the list.
use super::{Leaves, PanelCursor, panel::PanelItem, panel_rows::MENTION_INSET};
use crate::i18n::t;
use crate::review::view::counted;
use crate::{
    document::DocumentView,
    review::{
        shown::{Name, Place},
        text,
    },
    ui,
};
use gpui::{AnyElement, App, Context, SharedString, Window, div, prelude::*, px};
use mdoc_session::open::Choice;

const CANCEL: &str = "list-keep-cancel";
const KEEP: &str = "list-keep-all";

/// A name the list asks about, and the state it was asked in: any change
/// since takes the question back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ListKeep {
    pub(super) name: u64,
    /// What it takes of it.
    choice: Choice,
    /// Not a name, else Keep.
    not_a_name: bool,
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
        // Nothing is kept in a Project (#1429).
        if self.project.link().is_none() {
            self.leave_asking(name, false, window, cx);
        }
    }

    /// Not a name for a name in the list: at once.
    pub(crate) fn not_a_name_identity(
        &mut self,
        name: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_asking(name, true, window, cx);
    }

    /// Both take the words that the row shows at the press, whatever the
    /// questions bring under it once they are read to the end. Where no place
    /// has them, the list asks, and says what AI will see.
    fn leave_asking(
        &mut self,
        name: u64,
        not_a_name: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pii.scanning() || !self.can_copy_markdown() {
            return;
        }
        let Some(words) = self.pii.shown.name(name).map(Name::words) else {
            return;
        };
        self.read_questions(cx);
        let Some((choice, seen)) = self.words_of(name, &words) else {
            return;
        };
        let mut leaves = self.leaves(choice);
        if seen && (not_a_name || leaves.places < 2) {
            self.leave_in_list(choice, not_a_name, cx);
            return;
        }
        leaves.fewer |= !seen;
        self.pii.mapping.list_keep = Some(ListKeep {
            name,
            choice,
            not_a_name,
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

    pub(super) fn confirm_list_keep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = self.list_keep(cx);
        self.pii.mapping.landing = Some(self.cursor_place(cx));
        if self.close_list_keep(window, cx)
            && let Some(ask) = asked
        {
            self.leave_in_list(ask.choice, ask.not_a_name, cx);
        }
    }

    fn leave_in_list(&mut self, choice: Choice, not_a_name: bool, cx: &mut Context<Self>) {
        if !not_a_name {
            self.keep(choice, cx);
        } else if self.leave_out(choice, cx) && self.pii.popup.is_some() {
            self.pii.close_popup();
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

    pub(super) fn keep_question_row(&self, index: usize, leaves: Leaves) -> AnyElement {
        let asked = self.pii.mapping.list_keep;
        let place = asked.and_then(|ask| self.pii.shown.at(ask.choice.at));
        let words = place.map_or(Default::default(), Place::label);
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
        let (answer, whole) = match self.pii.mapping.list_keep {
            Some(ask) if ask.not_a_name => (text::not_a_name(leaves), text::not_a_name(leaves)),
            _ => {
                let keep = "Keep as written in {n} places";
                let whole = counted(keep, leaves.places, text::keep_in);
                (text::keep_answer(leaves), whole)
            }
        };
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
                self.fixed_control(KEEP, answer, true, cx)
                    .aria_label(whole)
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
