//! Variant proposals: one running search for the known names' other forms,
//! and one latest request waiting to replace it.
use crate::document::DocumentView;
use gpui::Context;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(super) struct DiscoveryJob {
    pub cancel: Arc<AtomicBool>,
    pub ticket: u64,
}
impl DocumentView {
    /// The text changed and its names are still being found again: find them
    /// at once, for a job that reads the review's names and may clear it (a
    /// move). Its proposals would be lost otherwise (#1513).
    pub(crate) fn find_names_now(&mut self, cx: &mut Context<Self>) {
        if !self.pii.review.awaiting_discovery() {
            return;
        }
        let text = self.editor.read(cx).text().to_owned();
        self.pii.review.refresh(&text);
        self.refresh_review_exclusions(cx);
        cx.notify();
    }

    /// Tests: what finds the names now is not done before the write that
    /// runs beside it.
    #[cfg(test)]
    pub(crate) fn lose_discovery(&mut self) {
        self.pii.discovery_job = None;
        self.pii.discovery_pending = false;
    }

    pub(super) fn schedule_pii_discovery(&mut self, cx: &mut Context<Self>) {
        if self.pii.review.variants().is_empty() {
            // Nothing to find: an edit's discovery is done at once, or the
            // tab would stay "checking" (an Undo back to scanned text owes no
            // edit scan to end it).
            if self.pii.review.awaiting_discovery() {
                let text = self.editor.read(cx).text().to_owned();
                self.pii.review.refresh(&text);
            }
            return;
        }
        if let Some(job) = &self.pii.discovery_job {
            job.cancel.store(true, Ordering::Relaxed);
            self.pii.discovery_pending = true;
            return;
        }
        self.pii.discovery_pending = false;
        let input = self.pii.review.discovery_input();
        let revision = self.editor.read(cx).revision();
        let identity = self.session.generation;
        let ticket = self.pii.generation;
        let cancel = Arc::new(AtomicBool::new(false));
        self.pii.discovery_job = Some(DiscoveryJob {
            cancel: cancel.clone(),
            ticket,
        });
        let task = cx
            .background_executor()
            .spawn(async move { input.run(&cancel) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if !this
                    .pii
                    .discovery_job
                    .as_ref()
                    .is_some_and(|j| j.ticket == ticket)
                {
                    return;
                }
                this.pii.discovery_job = None;
                if revision == this.editor.read(cx).revision()
                    && identity == this.session.generation
                    && let Some(result) = result
                {
                    this.pii.review.apply_discovery(result);
                    // A write or fold made while it was finding them lacked
                    // them: write and fold it again.
                    this.review_changed(cx);
                    cx.notify();
                }
                if this.pii.discovery_pending {
                    this.schedule_pii_discovery(cx);
                } else {
                    this.resume_edit_scan(cx);
                }
                if !this.pii.finding_names() {
                    cx.emit(crate::workspace::TabEvent::NamesFound);
                }
            });
        })
        .detach();
    }
}
