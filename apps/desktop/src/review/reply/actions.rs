//! What the AI reply box does on a tab: filling and following it,
//! showing the Reply view, copying the reply and saving it once it
//! settles.
use super::{ReplyEffect, reply_marks};
use crate::document::DocumentView;
use crate::review::{compare::CompareMode, restore::UNRESOLVED_ID, text};
use gpui::{Context, Entity, Focusable, Window, prelude::*};

impl DocumentView {
    /// The box is an editor so a reply keeps its lines; it is made when the
    /// Share tab first draws. It is plain text, so a paste is kept exactly
    /// as the AI wrote it: no Markdown paste or Enter rules. The caret stays
    /// in view in its scrolling box.
    pub(crate) fn ensure_reply_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.reply_box.is_some() {
            return;
        }
        let text = self.reply.text().to_owned();
        let scroll = self.reply_scroll.clone();
        let editor = cx.new(|cx| {
            let mut editor = crate::document::new_editor(window, cx)
                .with_placeholder_fn(|| crate::i18n::t(text::PASTE_THE_AIS_REPLY));
            editor.set_plain_text(true);
            editor.set_autoscroll(scroll);
            editor.set_text(text, cx);
            // Unlike the document editor, this field participates in the
            // Share panel's Tab order. Clones share the focus metadata.
            editor.focus_handle(cx).tab_index(0).tab_stop(true);
            editor
        });
        let subscription = cx.subscribe_in(&editor, window, |this, editor, event, window, cx| {
            match event {
                // A paste over all of it is a new reply's text (decision 9.5).
                mdoc_editor::EditorEvent::Transaction(transaction) => {
                    let all = 0..this.reply.text().len();
                    let over = (transaction.changes.iter())
                        .flat_map(|change| &change.edits)
                        .any(|edit| edit.range == all && edit.new_len > 0);
                    if over && !all.is_empty() {
                        this.reply.pasted_over();
                    }
                }
                mdoc_editor::EditorEvent::Changed => {
                    let text = editor.read(cx).text().to_owned();
                    let effects = this.reply.edited(&text, this.showing_reply());
                    this.carry_out_reply(effects, window, cx);
                }
                _ => {}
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
        if self.reply.exists() {
            self.reply.pasted_over();
        }
        let effects = self.reply.edited(text, self.showing_reply());
        self.carry_out_reply(effects, window, cx);
    }

    /// Empty the box, as clearing it by hand does: its draft is saved
    /// nowhere, and a save waiting for it finds nothing to save.
    pub(crate) fn empty_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.reply_box().cloned() {
            editor.update(cx, |editor, cx| editor.set_text(String::new(), cx));
        }
        let effects = self.reply.edited("", self.showing_reply());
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

    /// Bring the reply's restoration up to date with the reply and the
    /// names its door gives now.
    pub(crate) fn refresh_reply(&mut self) -> bool {
        let names = self.pii.review.names().names();
        self.reply.refresh(names)
    }

    /// The box's saved reply as the Vault holds it now, read with its
    /// owner's `table` as of one moment (`Vault::reply_names`): restored
    /// from the door while that is the same table as read, else from
    /// `table`; an edit keeps it while its owner is where the document is.
    pub(crate) fn reread_reply(
        &mut self,
        reply: mdoc_vault::Reply,
        table: &mdoc_vault::NamesTable,
    ) {
        let door = self.pii.review.names();
        let names = table.views();
        let own = (door.revision() != table.revision || door.names() != names).then_some(names);
        let kept = match &reply.owner {
            mdoc_vault::ReplyOwner::Project(id) => {
                (self.project.link()).is_some_and(|link| &link.id == id)
            }
            mdoc_vault::ReplyOwner::Document(_) => true,
        };
        self.reply.reread(reply, own, kept);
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
        if self.reply.unsaved().is_none() {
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
