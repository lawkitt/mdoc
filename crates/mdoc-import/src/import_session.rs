//! Single pending import/OCR job: busy flags, generation-tagged completions,
//! and the OCR continuation that resumes a conversion after setup.
use crate::import;
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// Held by both the tab and its worker, including while OCR dialogs are open.
/// Closing a tab cannot admit new work until its synchronous worker exits.
pub struct ImportPermit(Arc<AtomicBool>);

impl ImportPermit {
    pub fn acquire(busy: &Arc<AtomicBool>) -> Option<Arc<Self>> {
        busy.compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed)
            .ok()
            .map(|_| Arc::new(Self(busy.clone())))
    }
}

impl Drop for ImportPermit {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Default)]
pub struct ImportSession {
    busy: bool,
    recognizing: bool,
    pending: Option<(u64, Result<import::Imported, import::ImportError>)>,
    ocr_continuation: Option<(u64, PathBuf)>,
}

pub enum ImportCompletion {
    Stale,
    Ready(Box<Result<import::Imported, import::ImportError>>),
}

impl ImportSession {
    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn has_ocr_continuation(&self) -> bool {
        self.ocr_continuation.is_some()
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    pub fn recognizing(&self) -> bool {
        self.recognizing
    }

    pub fn wait_for_ocr(&mut self) {
        self.busy = true;
        self.recognizing = false;
    }

    pub fn defer_for_setup(&mut self, generation: u64, path: PathBuf) {
        self.wait_for_ocr();
        self.ocr_continuation = Some((generation, path));
    }

    /// Installation is global; only resuming the import depends on identity.
    /// Failure calls `finish` instead, retaining the continuation for retry.
    pub fn resume_after_setup(&mut self, generation: u64) -> Option<PathBuf> {
        let (pending_generation, path) = self.ocr_continuation.take()?;
        self.finish();
        (pending_generation == generation).then_some(path)
    }

    /// Admit one job; a second request while busy is refused (existing
    /// import rule, now enforced at the admission point).
    pub fn begin(&mut self, recognizing: bool) -> bool {
        if self.busy {
            return false;
        }
        self.busy = true;
        self.recognizing = recognizing;
        self.pending = None;
        self.ocr_continuation = None;
        true
    }

    pub fn complete(
        &mut self,
        generation: u64,
        result: Result<import::Imported, import::ImportError>,
    ) {
        self.pending = Some((generation, result));
    }

    /// Consume the pending completion while dialogs allow it. Stale
    /// completions (document changed meanwhile) clear busy without mutation.
    pub fn take_ready(&mut self, generation: u64, prompting: bool) -> Option<ImportCompletion> {
        if prompting {
            return None;
        }
        let (pending_generation, result) = self.pending.take()?;
        self.finish();
        Some(if pending_generation == generation {
            ImportCompletion::Ready(Box::new(result))
        } else {
            ImportCompletion::Stale
        })
    }

    pub fn finish(&mut self) {
        self.busy = false;
        self.recognizing = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_completion_releases_job_without_returning_result() {
        let mut session = ImportSession::default();
        assert!(session.begin(false));
        session.complete(1, Err(crate::import::ImportError::Damaged));
        assert!(matches!(
            session.take_ready(2, false),
            Some(ImportCompletion::Stale)
        ));
        assert!(!session.busy);
        assert!(session.pending.is_none());
        assert!(session.begin(false));
    }
}
