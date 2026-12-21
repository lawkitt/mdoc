//! Copy Markdown: the whole text to the clipboard, and the Copied feedback
//! that follows a copy.
use super::{CopyMarkdown, DocumentView};
use gpui::{Context, Window};
use std::time::Duration;

/// "Copied" shows this long after a copy from a document, or from the
/// Reply page.
pub(crate) const COPIED_FOR: Duration = Duration::from_secs(2);

impl DocumentView {
    pub(crate) fn can_copy_markdown(&self) -> bool {
        !self.lifecycle.loading() && !self.lifecycle.unavailable() && !self.lifecycle.source_only()
    }

    pub(crate) fn copy_markdown(
        &mut self,
        _: &CopyMarkdown,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_copy_markdown() {
            return;
        }
        // The whole text, copied by hand: marked unless all of it is clean.
        let all = 0..self.editor.read(cx).text().len();
        let item = self.hand_copy_item(all, cx);
        crate::app::clipboard::write(cx, item);
        // Its aliases left: the window records them.
        let text = self.editor.read(cx).text().to_string();
        cx.emit(crate::workspace::TabEvent::Left(text));
        self.copied_for_ai = false;
        self.copied_reply = false;
        self.show_copy_feedback(cx);
    }

    pub(crate) fn show_copy_feedback(&mut self, cx: &mut Context<Self>) {
        // Replacing the task restarts feedback; typing and document transitions cancel it.
        // The copy replaces the clipboard a Pseudonymize Clipboard notice described.
        self.clipboard_notice.clear();
        self.copy_feedback = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            let _ = this.update(cx, |this, cx| {
                this.copy_feedback = None;
                cx.notify();
            });
        }));
        cx.notify();
    }
}
