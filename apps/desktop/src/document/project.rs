//! What a tab does with its Project's mapping: its changes fold into the
//! Project after a short pause, and a member document loaded without its
//! review gets the Project's mapping back.
use super::{DocumentView, ProjectEffect};
use crate::workspace::{self, ProjectLink};
use gpui::{App, Context};
use mdoc_pii::restore::ExportedIdentity;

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

    /// Whether a mapping change waits to be folded into the Project: not an
    /// undecided mark, which is no name of the Project's yet.
    pub(crate) fn project_save_pending(&self, cx: &App) -> bool {
        self.project_save.is_some() || self.mark_decided(cx)
    }

    /// A fold held an undecided mark out, and it is decided since.
    fn mark_decided(&self, cx: &App) -> bool {
        self.held_project_save.is_some() && self.undecided_mark(cx).is_none()
    }

    /// What a fold gives the Project: this tab's names, its Not a name
    /// pairs and its kept ones. A mark whose popup is still open waits: the
    /// names are those before it, and they fold again once it is decided.
    #[allow(clippy::type_complexity)]
    pub(crate) fn project_names(
        &mut self,
        cx: &mut Context<Self>,
    ) -> (
        Vec<ExportedIdentity>,
        Vec<(String, String)>,
        Vec<(String, String)>,
    ) {
        let undecided = self.undecided_mark(cx);
        let before =
            (undecided.as_ref()).and_then(|(_, before)| self.pii.review().as_before(*before));
        if undecided.is_none() {
            self.held_project_save = None;
        } else if self.held_project_save.is_none() {
            self.held_project_save = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(250))
                        .await;
                    let decided = this.update(cx, |this, cx| {
                        if this.undecided_mark(cx).is_some() {
                            return false;
                        }
                        cx.emit(workspace::TabEvent::Project(
                            workspace::ProjectEvent::Changed,
                        ));
                        true
                    });
                    if !matches!(decided, Ok(false)) {
                        break;
                    }
                }
            }));
        }
        let review = before.as_ref().unwrap_or(self.pii.review());
        (
            review.export_identities(),
            review.not_a_name_pairs(),
            review.kept_pairs(),
        )
    }

    /// A job is folding the mapping now (ADR 0130): the waiting fold is
    /// done. Returns whether one waited.
    pub(crate) fn take_project_save(&mut self, cx: &App) -> bool {
        let decided = self.mark_decided(cx);
        self.project_save.take().is_some() || decided
    }

    /// Give a member document loaded without its review its Project's
    /// identities. Alias tokens in the text become applied replacements
    /// that can be restored.
    pub(crate) fn open_project_mapping(
        &mut self,
        link: ProjectLink,
        identities: &[ExportedIdentity],
        reserved: &[String],
        cx: &mut Context<Self>,
    ) -> usize {
        self.project.attach(Some(link));
        self.project.set_names(identities.to_vec());
        self.open_names(identities, reserved, cx)
    }

    /// Seed the review of a document loaded without one with `identities`:
    /// its Project's, or its own while Unfiled.
    pub(crate) fn open_names(
        &mut self,
        identities: &[ExportedIdentity],
        reserved: &[String],
        cx: &mut Context<Self>,
    ) -> usize {
        let text = self.editor.read(cx).text().to_owned();
        let history = self.editor.read(cx).history_id();
        let review = self.pii.review_mut();
        review.reserve_aliases(reserved);
        let ids = review.seed(identities, &text);
        let linked = review.relink(&text, identities, &ids, history);
        // Saved and restored at once, the review is anchored to this history
        // state, as a reopened document's is, so Not a name and Keep can take
        // its replacements back before any edit.
        match self.saved_review() {
            Some(saved) => self.restore_review(saved, cx),
            None => self.review_changed(cx),
        }
        cx.notify();
        linked
    }
}
