//! Keeping a tab in step with its names table: after every action on the
//! table, its own or another document's, and at open, the tab renders its
//! replaced occurrences as their names show, as one edit outside Undo
//! (names-saved.md); an Undo or Redo is rendered too, and a forgotten
//! name's occurrence it took back is replaced again (#1698).
mod view;
use super::text;
use crate::{document::DocumentView, ui::text_field};
use gpui::{AppContext, Context, Focusable, Window};
use mdoc_pii::{Review, render::Rendering};
use mdoc_session::review::follow;

/// A tab as the core keeps it in step with its names.
pub(super) struct Following<'a, 'b> {
    pub view: &'a mut DocumentView,
    pub cx: &'a mut Context<'b, DocumentView>,
}

impl follow::Shown for Following<'_, '_> {
    fn text(&self) -> String {
        self.view.editor.read(self.cx).text().to_owned()
    }
    fn review(&mut self) -> &mut Review {
        &mut self.view.pii.review
    }
    fn render(&mut self, rendering: Rendering) -> bool {
        self.view.apply_rendering(rendering, self.cx)
    }
    fn unread(&mut self, why: String) {
        self.view.pii.error = Some(text::could_not_follow(why));
    }
}

impl DocumentView {
    /// Forget here the names its table forgot (one and those merged into
    /// it), whose wordings were `originals`: their occurrences stay
    /// replaced.
    pub(crate) fn forget_names(&mut self, originals: &[String], cx: &mut Context<Self>) {
        self.pii.cancel();
        self.pii.review.follow_forgotten();
        self.pii.mapping.forget_project_originals(originals);
        self.review_changed(cx);
        if follow::after_forget(&mut Following { view: self, cx }) {
            self.review_changed(cx);
        }
        cx.notify();
    }
    /// Its table forgets the name called `alias`, whose wordings were
    /// `originals`, and this tab follows (tests).
    #[cfg(test)]
    pub(crate) fn forget_in_table(
        &mut self,
        alias: &str,
        originals: &[String],
        cx: &mut Context<Self>,
    ) {
        let key = self.key_of(alias);
        self.pii
            .review
            .names()
            .forget(&key)
            .expect("its table forgets it");
        self.forget_names(originals, cx);
    }
    /// The key of this tab's identity called `alias` (tests).
    #[cfg(test)]
    pub(crate) fn key_of(&self, alias: &str) -> String {
        let review = &self.pii.review;
        let id = crate::names::called(review, alias).expect("an identity has the alias");
        review.identity(id).unwrap().key.clone()
    }
    /// Follow the table after an action on it, and at a reopen: render
    /// the text, and propose the names it holds that this tab lacks where
    /// the text has their wordings (#1955, decision 11).
    pub(crate) fn follow_names(&mut self, cx: &mut Context<Self>) {
        if follow::follow_names(&mut Following { view: self, cx }) {
            self.review_changed(cx);
        } else {
            self.sync_annotations(cx);
        }
        self.follow_alias_field(cx);
        cx.notify();
    }
    /// The card's alias field shows its name's alias now, unless the user
    /// typed in it: left as it was, the next Replace would take the old
    /// alias for a rename.
    fn follow_alias_field(&mut self, cx: &mut Context<Self>) {
        if let Some((alias, _)) = self.selected_name()
            && self.pii.mapping.alias_outdated(&alias, cx)
        {
            self.pii.mapping.give_alias(alias, cx);
        }
    }
    /// Read its table as stored, before an action: whether another handle
    /// changed it since. None, the error told, when it can't be read.
    pub(super) fn read_names(&mut self, cx: &mut Context<Self>) -> Option<bool> {
        (self.pii.review.names().reload())
            .map_err(|error| {
                self.pii.error = Some(text::could_not_follow(error));
                cx.notify();
            })
            .ok()
    }
    /// [`Self::read_names`], and follow what changed before an action that
    /// reads what the review holds, its proposals of forgotten names under
    /// new ones; false when the table refuses.
    pub(super) fn follow_stored(&mut self, cx: &mut Context<Self>) -> bool {
        let changed = self.read_names(cx);
        if changed == Some(true) {
            self.follow_names(cx);
            cx.emit(crate::workspace::TabEvent::NamesReloaded);
        }
        let named = changed.map(|_| self.pii.review.bring_up());
        // A forgotten name's finds have a new name, with its own alias.
        self.follow_alias_field(cx);
        if let Some(Err(error)) = &named {
            self.pii.error = Some(error.clone());
            cx.notify();
        }
        matches!(named, Some(Ok(_)))
    }
    /// [`Self::follow_stored`], for an action on places in the text as
    /// shown: false, to be tried again, when following changed the text.
    pub(super) fn follow_stored_in_place(&mut self, cx: &mut Context<Self>) -> bool {
        let shown = self.editor.read(cx).revision();
        if !self.follow_stored(cx) {
            return false;
        }
        let same = self.editor.read(cx).revision() == shown;
        if !same {
            self.pii.error = Some(text::DOCUMENT_CHANGED_TRY_AGAIN.into());
            cx.notify();
        }
        same
    }
    /// Render the text as the table shows its names now. Whether it changed.
    pub(crate) fn render_names(&mut self, cx: &mut Context<Self>) -> bool {
        follow::render_names(&mut Following { view: self, cx })
    }
    /// Make `rendering`'s edits as one edit outside Undo, which the review
    /// follows. Whether it changed the text.
    fn apply_rendering(&mut self, rendering: Rendering, cx: &mut Context<Self>) -> bool {
        if rendering.is_empty() {
            return false;
        }
        let edits = rendering.edits();
        let (revision, source) = {
            let editor = self.editor.read(cx);
            (editor.revision(), editor.text().to_owned())
        };
        if !(self.editor).update(cx, |e, cx| e.replace_untracked(revision, &edits, cx)) {
            self.pii.error = Some(text::DOCUMENT_CHANGED_TRY_AGAIN.into());
            return false;
        }
        let editor = self.editor.read(cx);
        let transaction = editor
            .last_transaction()
            .cloned()
            .expect("a render is a transaction");
        let after = editor.text().to_owned();
        self.pii.review.on_render(rendering, &transaction, &after);
        self.pii
            .decisions
            .follow(&self.editor.read(cx).history_path());
        self.sync_annotations(cx);
        self.roll_replaced(&edits, &source, cx);
        true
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
