//! How replaced names are drawn: Text shows each in its real wording with a
//! blue double underline while the text keeps the alias; For AI shows the
//! aliases as they leave, read-only. Either way a name is one unit the caret
//! steps over, and a switch keeps the caret and its line where they were.
use crate::document::DocumentView;
use gpui::{Context, Window};
use mdoc_editor::NameSpan;

impl DocumentView {
    /// The text shows For AI rather than Text.
    pub(crate) fn shows_for_ai(&self) -> bool {
        self.pii.for_ai
    }

    /// Switch between Text and For AI, keeping the caret and its line's
    /// place on screen.
    pub(crate) fn show_for_ai(
        &mut self,
        for_ai: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare.is_some() {
            self.close_compare(window, cx);
        }
        if self.pii.for_ai == for_ai {
            return;
        }
        let editor = self.editor.read(cx);
        let before = editor.caret_bounds().map(|b| b.top());
        self.pii.for_ai = for_ai;
        self.editor
            .update(cx, |editor, cx| editor.set_read_only(for_ai, cx));
        self.sync_annotations(cx);
        // Every line around the caret re-wraps; once it has, move the view
        // so the caret's line sits where it was.
        if let Some(before) = before {
            cx.on_next_frame(window, move |this, window, cx| {
                let Some(after) = this.editor.read(cx).caret_bounds().map(|b| b.top()) else {
                    return;
                };
                let mut offset = this.scroll.offset();
                offset.y -= after - before;
                offset.y = offset.y.min(gpui::px(0.));
                this.scroll.set_offset(offset);
                window.refresh();
            });
        }
        cx.notify();
    }

    /// The names the editor keeps whole, each with its drawn wording in
    /// Text: the applied replacements still standing as written, a
    /// forgotten name's in its alias (no wording of it comes back).
    pub(crate) fn name_spans(&self, text: &str) -> Vec<NameSpan> {
        let review = &self.pii.review;
        let for_ai = self.pii.for_ai;
        review
            .applied()
            .iter()
            .filter(|a| text.get(a.range.clone()) == Some(a.step.after.as_ref()))
            .map(|a| {
                let wording = review.applied_wording(a);
                let display = (!for_ai && wording.as_ref() != a.step.after.as_ref())
                    .then(|| gpui::SharedString::from(wording.to_string()));
                NameSpan {
                    range: a.range.clone(),
                    display,
                }
            })
            .collect()
    }
}
