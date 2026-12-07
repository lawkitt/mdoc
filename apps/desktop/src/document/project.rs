//! What a tab does with its Project's mapping: its changes fold into the
//! Project after a short pause.
use super::{DocumentView, ProjectEffect};
use crate::workspace;
use gpui::Context;

impl DocumentView {
    /// Ask the workspace to fold this tab's mapping into its Project, once
    /// changes settle.
    pub(crate) fn schedule_project_save(&mut self, cx: &mut Context<Self>) {
        // Every mapping change passes here, in a Project or not: the AI
        // reply's aliases follow renumbering, and the document saves its
        // review.
        self.follow_reply_aliases_soon(cx);
        self.schedule_autosave(cx);
        let effect = self.project.mapping_changed();
        self.carry_out_project_link(effect, cx);
    }

    pub(crate) fn carry_out_project_link(
        &mut self,
        effect: Option<ProjectEffect>,
        cx: &mut Context<Self>,
    ) {
        match effect {
            None => {}
            Some(ProjectEffect::SaveSoon) => {
                self.project_save = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(700))
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        this.project_save = None;
                        cx.emit(workspace::TabEvent::Project(
                            workspace::ProjectEvent::Changed,
                        ));
                    });
                }));
            }
            Some(ProjectEffect::CancelSave) => self.project_save = None,
            Some(ProjectEffect::Repaint) => cx.notify(),
        }
    }

    /// Whether a mapping change waits to be folded into the Project.
    pub(crate) fn project_save_pending(&self) -> bool {
        self.project_save.is_some()
    }

    /// A job is folding the mapping now (ADR 0130): the waiting fold is
    /// done. Returns whether one waited.
    pub(crate) fn take_project_save(&mut self) -> bool {
        self.project_save.take().is_some()
    }
}
