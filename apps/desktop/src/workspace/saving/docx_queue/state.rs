//! The DOCX queue's state: jobs waiting for the one supervised worker, one
//! running at a time. No GPUI.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// A tab's request to convert `path`, valid for its `generation`.
#[derive(Clone, Debug)]
pub(in crate::workspace) struct DocxJob {
    pub(in crate::workspace) id: u64,
    pub(in crate::workspace) path: PathBuf,
    pub(in crate::workspace) generation: u64,
    pub(in crate::workspace) cancel: Arc<AtomicBool>,
}

/// What the workspace view carries out for a queue transition.
#[derive(Debug)]
pub(in crate::workspace) enum DocxEffect {
    /// Run this job in its tab's document.
    Run(DocxJob),
}

#[derive(Default)]
pub(in crate::workspace) struct DocxQueue {
    waiting: VecDeque<DocxJob>,
    /// The tab and generation of the job running now.
    running: Option<(u64, u64)>,
}

impl DocxQueue {
    pub(in crate::workspace) fn push(&mut self, job: DocxJob) {
        self.waiting.push_back(job);
    }

    /// The next job to run, unless one is running. Cancelled jobs and jobs
    /// whose tab has no document (`open` is false) are dropped.
    pub(in crate::workspace) fn next(&mut self, open: impl Fn(u64) -> bool) -> Option<DocxEffect> {
        if self.running.is_some() {
            return None;
        }
        while let Some(job) = self.waiting.pop_front() {
            if job.cancel.load(Ordering::Relaxed) || !open(job.id) {
                continue;
            }
            self.running = Some((job.id, job.generation));
            return Some(DocxEffect::Run(job));
        }
        None
    }

    /// Tab `id`'s job for `generation` ended; a stale report changes
    /// nothing.
    pub(in crate::workspace) fn finished(&mut self, id: u64, generation: u64) {
        if self.running == Some((id, generation)) {
            self.running = None;
        }
    }

    /// Tab `id` closed: its waiting jobs go. A running job ends by itself.
    pub(in crate::workspace) fn forget(&mut self, id: u64) {
        self.waiting.retain(|job| job.id != id);
    }
}
