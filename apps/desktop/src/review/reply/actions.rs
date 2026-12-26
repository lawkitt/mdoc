//! What the AI reply box does on a tab: filling and following it,
//! showing the Reply view, copying the reply and saving it once it
//! settles.
use super::reply_marks;
use crate::document::DocumentView;
use crate::review::{compare::CompareMode, restore::UNRESOLVED_ID};
use gpui::{Context, Entity, Focusable, Window, prelude::*};
use mdoc_session::open::ReplyEffect;

impl DocumentView {
    /// The box is an editor so a reply keeps its lines; it is made when the
    /// Replies tab first draws. It is plain text, so a paste is kept exactly
    /// as the AI wrote it: no Markdown paste or Enter rules. The caret stays
    /// in view in its scrolling box.
    pub(crate) fn ensure_reply_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.reply_box.is_some() {
            return;
        }
        let text = self.reply.text().to_owned();
        let scroll = self.reply_scroll.clone();
        let editor = cx.new(|cx| {
            let mut editor = crate::document::new_editor(window, cx);
            editor.set_plain_text(true);
            editor.set_autoscroll(scroll);
            editor.set_text(text, cx);
            // Unlike the document editor, this field participates in the
            // Replies tab's focus order. Clones share the focus metadata.
            editor.focus_handle(cx).tab_index(0).tab_stop(true);
            editor
        });
        let subscription = cx.subscribe_in(&editor, window, |this, editor, event, window, cx| {
            if let mdoc_editor::EditorEvent::Changed = event {
                let editor = editor.read(cx);
                let text = editor.text().to_owned();
                let all = 0..this.reply.text().len();
                // None for an Undo or a Redo.
                let edits = match editor.last_transaction().map(|one| &*one.changes) {
                    Some([change]) => &*change.edits,
                    _ => &[],
                };
                // A paste over all of it is a new reply's text.
                let over = edits.iter().any(|edit| edit.range == all);
                let (showing, vault) = (this.showing_reply(), this.pii.vault());
                let effects = (this.reply).edited(&text, edits, over, showing, vault.map(|v| &**v));
                this.carry_out_reply(effects, window, cx);
            }
        });
        self.reply_box = Some((editor, subscription));
    }

    pub(crate) fn reply_box(&self) -> Option<&Entity<mdoc_editor::EditorState>> {
        self.reply_box.as_ref().map(|(editor, _)| editor)
    }

    /// Fill the box, as a paste does (tests and headless renders).
    #[cfg(any(
        test,
        all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        )
    ))]
    pub(crate) fn fill_reply(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_reply_box(window, cx);
        if let Some(editor) = self.reply_box().cloned() {
            editor.update(cx, |editor, cx| editor.set_text(text.to_owned(), cx));
        }
        let (showing, vault) = (self.showing_reply(), self.pii.vault());
        let effects = (self.reply).edited(text, &[], true, showing, vault.map(|v| &**v));
        self.carry_out_reply(effects, window, cx);
    }

    /// Empty the box, as clearing it by hand does: its draft is saved
    /// nowhere, and a save waiting for it finds nothing to save.
    pub(crate) fn empty_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.reply_box().cloned() {
            editor.update(cx, |editor, cx| editor.set_text(String::new(), cx));
        }
        let effects = (self.reply).edited("", &[], true, self.showing_reply(), None);
        self.carry_out_reply(effects, window, cx);
    }

    /// Whether the Reply view is the one open.
    fn showing_reply(&self) -> bool {
        self.compare.as_ref().map(|c| c.mode) == Some(CompareMode::Reply)
    }

    fn carry_out_reply(
        &mut self,
        effects: Vec<ReplyEffect>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for effect in effects {
            match effect {
                ReplyEffect::Store => self.save_reply_soon(cx),
                ReplyEffect::ShowReply => {
                    // Typing goes on in the box while the view opens beside it.
                    let focused = window.focused(cx);
                    self.show_reply(window, cx);
                    if let Some(focus) = focused {
                        window.focus(&focus, cx);
                    }
                }
                ReplyEffect::LeaveReply => {
                    if self.showing_reply() {
                        let focused = window.focused(cx);
                        self.close_compare(window, cx);
                        if let Some(focus) = focused {
                            window.focus(&focus, cx);
                        }
                    }
                }
            }
        }
        cx.notify();
    }

    /// Reads the reply anew where it or its names changed.
    pub(crate) fn refresh_reply(&mut self) -> bool {
        let vault = self.pii.vault().cloned();
        let document = self.pii.open().id().map(str::to_owned);
        self.reply.refresh(vault.as_deref(), document.as_deref())
    }

    /// Its reply, its names or its document's place may have changed: the box
    /// shows them so. False where it is to be emptied ([`Self::empty_reply`]).
    pub(crate) fn follow_reply(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(vault) = self.pii.vault().cloned() else {
            return true;
        };
        let project = self.pii.open().project().map(str::to_owned);
        let stays = self.reply.follow(&vault, project.as_deref());
        if let Some(editor) = self.reply_box().cloned()
            && editor.read(cx).text() != self.reply.text()
        {
            let text = self.reply.text().to_owned();
            editor.update(cx, |editor, cx| editor.set_text(text, cx));
        }
        cx.notify();
        stays
    }

    /// Saves the box's reply, where it is not, as the answer to this document
    /// that it is. The id of the reply it holds.
    pub(crate) fn save_reply(&mut self, cx: &mut Context<Self>) -> Result<Option<String>, String> {
        self.reply_save = None;
        if !self.reply.is_unsaved() {
            return Ok(self.reply.saved_id().map(str::to_owned));
        }
        self.make_record(cx)?;
        let title = crate::workspace::reply_title(&self.display_name());
        let (Some(vault), Some(id)) = (self.pii.vault().cloned(), self.pii.open().id()) else {
            return Ok(None);
        };
        let id = id.to_owned();
        cx.notify();
        (self.reply.save(&vault, &id, title)).map_err(|error| error.to_string())
    }

    /// What a copy that just left says of the names is read here too.
    pub(crate) fn reply_outdated(&mut self, cx: &mut Context<Self>) {
        self.reply.outdated();
        cx.notify();
    }

    /// Copy reply: the restored text.
    pub(crate) fn copy_reply(&mut self, cx: &mut Context<Self>) {
        self.refresh_reply();
        if !self.reply.restorable() {
            return;
        }
        crate::app::clipboard::write(
            cx,
            crate::review::restored_clipboard::item(self.reply.restored().text.clone()),
        );
        self.copied_for_ai = false;
        self.copied_reply = true;
        self.show_copy_feedback(cx);
    }

    /// Open reply: the box's reply, saved now if it changed, on the Reply
    /// page.
    pub(crate) fn open_saved_reply(&mut self, cx: &mut Context<Self>) {
        if !self.reply.exists() {
            return;
        }
        self.reply_save = None;
        cx.emit(crate::workspace::TabEvent::Reply(
            crate::workspace::ReplyEvent::Settled { open: true },
        ));
    }

    /// Once the box's text settles, the workspace saves it; a cleared box
    /// saves nothing.
    fn save_reply_soon(&mut self, cx: &mut Context<Self>) {
        if !self.reply.is_unsaved() {
            self.reply_save = None;
            return;
        }
        self.reply_save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REPLY_SETTLE).await;
            let _ = this.update(cx, |this, cx| {
                this.reply_save = None;
                cx.emit(crate::workspace::TabEvent::Reply(
                    crate::workspace::ReplyEvent::Settled { open: false },
                ));
            });
        }));
    }

    /// Next unrecognised: show the Reply view at the next unresolved token.
    pub(crate) fn next_unrecognised(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_reply();
        let Some(range) = self.reply.next_unresolved() else {
            return;
        };
        if !self.showing_reply() {
            self.show_reply(window, cx);
        }
        let id = UNRESOLVED_ID | range.start as u64;
        if let Some(editor) = self.compare.as_ref().map(|c| c.reply_editor().clone()) {
            editor.update(cx, |editor, cx| editor.set_active_annotation(Some(id), cx));
        }
        self.reveal_in_reply(range.start, cx);
        cx.notify();
    }

    /// The reply editor's annotations: restored values in the original's
    /// gold, unresolved tokens red as in the restore tab.
    pub(in crate::review) fn reply_annotations(&self) -> Vec<mdoc_editor::SourceAnnotation> {
        reply_marks(self.reply.restored(), self.theme.get())
    }

    /// Focus the box (a click on its padding).
    pub(crate) fn focus_reply_box(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.reply_box() {
            window.focus(&editor.read(cx).focus_handle(cx), cx);
        }
    }
}

/// How long the box's text rests before it is saved, as a document's.
const REPLY_SETTLE: std::time::Duration = std::time::Duration::from_millis(700);
