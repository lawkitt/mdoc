//! Keeping a tab in step with its names table: after every action on the
//! table, its own or another document's, and at open, the tab renders its
//! replaced occurrences as their names show, as one edit outside Undo
//! (names-saved.md); an Undo or Redo is rendered too, and a forgotten
//! name's occurrence it took back is replaced again (#1698).
mod view;
use super::text;
use crate::{document::DocumentView, ui::text_field};
use gpui::{AppContext, Context, Focusable, Window};
use mdoc_pii::{
    names::NameRef,
    render::{Forgotten, Rendering},
};

impl DocumentView {
    /// Forget here the names its table forgot (one and those merged into
    /// it), whose wordings were `originals`: their occurrences stay
    /// replaced.
    pub(crate) fn forget_names(&mut self, originals: &[String], cx: &mut Context<Self>) {
        self.pii.cancel();
        self.pii.review.follow_forgotten();
        self.pii.mapping.forget_project_originals(originals);
        self.review_changed(cx);
        // A name merged into a forgotten one shows as itself again: its
        // occurrences take their own alias at once (#1743 item 8).
        let forgotten = self.pii.review.forgotten();
        self.render_after_travel(forgotten, cx);
        self.follow_names(cx);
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
    /// Follow the table after an action on it: render the text, and
    /// propose the names it holds that this tab lacks where the text has
    /// their wordings, a left-off one too (names-saved.md, `left_off`).
    pub(crate) fn follow_names(&mut self, cx: &mut Context<Self>) {
        self.follow_names_but(&[], cx);
    }
    /// [`Self::follow_names`] at a reopen: the wordings its review left
    /// off are not proposed again (#1527 Decision 55).
    pub(crate) fn follow_names_at_open(&mut self, cx: &mut Context<Self>) {
        let off = self.pii.review.left_off().to_vec();
        self.follow_names_but(&off, cx);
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
        let named = changed.map(|_| self.pii.review.name_forgotten_finds());
        if let Some(Err(error)) = &named {
            self.pii.error = Some(error.clone());
            cx.notify();
        }
        matches!(named, Some(Ok(())))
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
    fn follow_names_but(&mut self, left_off: &[NameRef], cx: &mut Context<Self>) {
        self.render_names(cx);
        let text = self.editor.read(cx).text().to_owned();
        if self.pii.review.propose_known_but(&text, left_off) > 0 {
            self.review_changed(cx);
        }
        cx.notify();
    }
    /// Render the text as the table shows its names now. Whether it changed.
    pub(crate) fn render_names(&mut self, cx: &mut Context<Self>) -> bool {
        let text = self.editor.read(cx).text().to_owned();
        match self.pii.review.rendering(&text) {
            Ok(rendering) => self.apply_rendering(rendering, cx),
            Err(error) => {
                self.pii.error = Some(text::could_not_follow(error));
                false
            }
        }
    }
    /// After an Undo or Redo: replace again the occurrences of names
    /// forgotten since that it took back, then render.
    pub(crate) fn render_after_travel(&mut self, forgotten: Forgotten, cx: &mut Context<Self>) {
        let text = self.editor.read(cx).text().to_owned();
        let rendering = self.pii.review.rendering_forgotten(forgotten, &text);
        self.apply_rendering(rendering, cx);
        self.render_names(cx);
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
