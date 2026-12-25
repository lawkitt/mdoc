//! The Project's names under the Replacements panel: the field that adds one,
//! and the list folding open.
mod view;
use super::text;
use crate::{document::DocumentView, ui::text_field};
use gpui::{AppContext, Context, Focusable, Window};

impl DocumentView {
    /// The card's alias field shows its name's alias now, unless the user
    /// typed in it: left as it was, the next Replace would take the old
    /// alias for a rename.
    pub(super) fn follow_alias_field(&mut self, cx: &mut Context<Self>) {
        if let Some((alias, _)) = self.selected_name()
            && self.pii.mapping.alias_outdated(&alias, cx)
        {
            self.pii.mapping.give_alias(alias, cx);
        }
    }

    /// Enter in the Project-name field: add its name to the Project and empty it.
    fn confirm_project_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.project_term.clone() else {
            return;
        };
        let term = input.read(cx).value().trim().to_string();
        if !term.is_empty() {
            cx.emit(crate::workspace::TabEvent::Project(
                crate::workspace::ProjectEvent::AddTerm(term),
            ));
        }
        input.update(cx, |input, cx| input.reset(cx));
        window.focus(&input.read(cx).focus_handle(cx), cx);
    }

    /// Esc in the Project-name field: empty it and return to the text.
    fn cancel_project_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = &self.project_term {
            input.update(cx, |input, cx| input.reset(cx));
        }
        window.focus(&self.editor.read(cx).focus_handle(cx), cx);
    }

    /// The names section's toggle: open it with its field focused, or fold it.
    fn toggle_project_names(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.project_names_open = !self.project_names_open;
        if self.project_names_open && self.project_term.is_none() {
            self.project_term = Some(cx.new(|cx| {
                text_field::SearchInput::new(cx)
                    .with_theme(self.theme.clone())
                    .with_key_context("ProjectName")
                    .with_placeholder(text::ADD_A_NAME_TO_THE_PROJECT)
            }));
        }
        if let Some(input) = self
            .project_term
            .clone()
            .filter(|_| self.project_names_open)
        {
            window.focus(&input.read(cx).focus_handle(cx), cx);
        }
        cx.notify();
    }
}
