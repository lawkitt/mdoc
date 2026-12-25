//! What a tab does with its Project's mapping: each change reaches the
//! Project as it is made.
use super::DocumentView;
use crate::workspace;
use gpui::Context;

impl DocumentView {
    /// The mapping changed: the document saves its review, and whatever else
    /// shows its names reads them again.
    pub(crate) fn mapping_changed(&mut self, cx: &mut Context<Self>) {
        self.schedule_autosave(cx);
        cx.emit(workspace::TabEvent::Project(
            workspace::ProjectEvent::Changed,
        ));
    }
}
