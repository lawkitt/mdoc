//! What a tab does with its Project's mapping: each change reaches the
//! Project as it is made.
use super::DocumentView;
use crate::workspace;
use gpui::Context;

impl DocumentView {
    /// The mapping changed: the document saves its review, the AI reply's
    /// aliases follow renumbering, and a member asks the workspace to take
    /// the change into its Project now.
    pub(crate) fn mapping_changed(&mut self, cx: &mut Context<Self>) {
        self.follow_reply_aliases_soon(cx);
        self.schedule_autosave(cx);
        if self.project.link().is_some() {
            cx.emit(workspace::TabEvent::Project(
                workspace::ProjectEvent::Changed,
            ));
        }
    }
}
