//! Scanning an edit: once typing pauses, the paragraphs edited since they
//! were scanned are scanned as a fresh document is (the name finder with
//! this tab's lists and categories), so a new name becomes a proposal. One
//! scan at a time; an edit cancels it.
//! Copy for AI starts it at once and waits for it.
use crate::document::DocumentView;
use gpui::{Context, Task};
use mdoc_session::open::ToScan;
use mdoc_store::settings;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// How long typing pauses before the edited paragraphs are scanned.
// timing: a pause long enough not to load the model on every word
const PAUSE: Duration = Duration::from_millis(1500);

/// The edit scan waiting for the pause, or running.
#[derive(Default)]
pub(crate) struct EditScan {
    pause: Option<Task<()>>,
    cancel: Option<Arc<AtomicBool>>,
    /// It was left while somebody typed in it: its first scan follows by
    /// itself, and is this tab's Find names.
    owed: bool,
}

impl EditScan {
    /// Waiting or running: what it finds may still change the review.
    pub(crate) fn pending(&self) -> bool {
        self.pause.is_some() || self.cancel.is_some()
    }

    pub(super) fn cancel(&mut self) {
        self.pause = None;
        if let Some(cancel) = self.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

/// What scans the edited text in tests, where no model is set up: the
/// rules alone, unless a test gives its own finds.
#[cfg(test)]
pub(crate) static TEST_SCAN: std::sync::Mutex<Option<TestScan>> = std::sync::Mutex::new(None);

#[cfg(test)]
pub(crate) type TestScan = fn(&str) -> Vec<mdoc_pii::Detection>;

#[cfg(test)]
thread_local! {
    static NEEDS_MODEL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl DocumentView {
    /// Tests: from now on on this thread, a missing model stops edit scans
    /// as in the app, instead of [`TEST_SCAN`] standing in for it.
    #[cfg(test)]
    pub(crate) fn edit_scans_need_a_model() {
        NEEDS_MODEL.set(true);
    }

    /// Whether what changed in the document waits for a scan by itself. One
    /// nobody looked through waits for Find names.
    fn edits_unscanned(&self) -> bool {
        let open = &self.pii.open;
        open.needs_scan() && (open.is_looked_through() || self.pii.edit_scan.owed)
    }

    /// Typing went on: scan the edited paragraphs once it pauses.
    pub(super) fn schedule_edit_scan(&mut self, cx: &mut Context<Self>) {
        self.pii.edit_scan.cancel();
        if !self.edits_unscanned() {
            return;
        }
        self.pii.edit_scan.pause = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _ = this.update(cx, |this, cx| {
                this.pii.edit_scan.pause = None;
                this.start_edit_scan(cx);
            });
        }));
    }

    /// Whether its names were looked for: a scan of all of it ran, or one
    /// owed since it was left mid-edit is due, whose result decides. An
    /// applied alias alone, such as a mark by hand, is no scan (#1821).
    pub(crate) fn names_looked_for(&self) -> bool {
        self.names_searched() || self.pii.edit_scan.owed
    }

    /// Whether a scan of all of it ran, not only came due: what the panel
    /// says, since without a model a due scan never runs.
    pub(super) fn names_searched(&self) -> bool {
        self.pii.open.is_looked_through()
    }

    /// Whether it waits for Find names: nobody looked through all of it, and
    /// no scan of its own is about to. Known names that show are no search.
    pub(crate) fn search_due(&self) -> bool {
        !self.names_searched() && !self.pii.edit_scan.pending()
    }

    /// A Vault document just loaded: one with names, which was changed after
    /// its scan, may have been left mid-edit. One never reviewed waits for
    /// Find names.
    pub(super) fn owe_if_left_mid_edit(&mut self, cx: &mut Context<Self>) {
        self.pii.edit_scan.owed = self.pii.open.needs_scan() && self.pii.open.was_scanned();
        self.schedule_edit_scan(cx);
    }

    /// Copy for AI: scan the edited paragraphs now rather than after the
    /// pause.
    pub(crate) fn scan_edits_now(&mut self, cx: &mut Context<Self>) {
        self.pii.edit_scan.pause = None;
        if self.pii.edit_scan.cancel.is_none() {
            self.start_edit_scan(cx);
        }
    }

    /// What the document asks about was read first: an edit scan whose pause
    /// ended meanwhile starts now.
    pub(super) fn resume_edit_scan(&mut self, cx: &mut Context<Self>) {
        if !self.pii.edit_scan.pending() && self.edits_unscanned() {
            self.start_edit_scan(cx);
        }
    }

    fn start_edit_scan(&mut self, cx: &mut Context<Self>) {
        // These go first; the look resumes this when done.
        if self.pii.looking() || self.pii.scanning() || !self.edits_unscanned() {
            return;
        }
        let Some(edited) = self.pii.open.to_scan() else {
            return;
        };
        let Ok(config) = self
            .preferences
            .borrow()
            .snapshot()
            .map(|p| p.pseudonymization)
        else {
            return;
        };
        let missing = mdoc_detect::SUPPORTED
            && self
                .model_panel
                .read(cx)
                .needs_setup(settings::Model::Pii(config.model));
        #[cfg(test)]
        let missing = missing && NEEDS_MODEL.get();
        if missing {
            // No name finder: the edits stay owed, and the document not Ready.
            // The header offers Find names from now on.
            cx.notify();
            return;
        }
        let identity = self.session.generation;
        let cancel = Arc::new(AtomicBool::new(false));
        self.pii.edit_scan.cancel = Some(cancel.clone());
        let text = edited.text.clone();
        let task = cx.background_executor().spawn({
            let cancel = cancel.clone();
            async move { scan(&text, &cancel, &config) }
        });
        cx.spawn(async move |this, cx| {
            let found = task.await;
            let _ = this.update(cx, |this, cx| {
                if !this
                    .pii
                    .edit_scan
                    .cancel
                    .as_ref()
                    .is_some_and(|c| Arc::ptr_eq(c, &cancel))
                {
                    return;
                }
                this.pii.edit_scan.cancel = None;
                this.take_edit_scan(identity, &edited, found, cx);
                cx.emit(crate::workspace::TabEvent::NamesFound);
            });
        })
        .detach();
    }

    /// The edit scan's finds, unless the text or document changed since.
    fn take_edit_scan(
        &mut self,
        identity: u64,
        edited: &ToScan,
        found: Result<Vec<mdoc_pii::Detection>, mdoc_detect::DetectError>,
        cx: &mut Context<Self>,
    ) {
        if identity != self.session.generation {
            return;
        }
        let found = match found {
            Ok(found) => found,
            // Another document holds the name finder: try again after the
            // pause.
            Err(mdoc_detect::DetectError::Busy | mdoc_detect::DetectError::Permit(_)) => {
                self.schedule_edit_scan(cx);
                return;
            }
            // Owed still: Copy for AI tries again, and says why it waits.
            Err(error) => {
                self.pii.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        if self.take_scan(edited, found, cx) {
            self.pii.edit_scan.owed = false;
        }
    }
}

/// The name finder over `text`, as Find names runs it.
#[cfg(not(test))]
fn scan(
    text: &str,
    cancel: &AtomicBool,
    config: &settings::PiiConfig,
) -> Result<Vec<mdoc_pii::Detection>, mdoc_detect::DetectError> {
    mdoc_detect::scan_config(text, cancel, config)
}

#[cfg(test)]
fn scan(
    text: &str,
    _: &AtomicBool,
    _: &settings::PiiConfig,
) -> Result<Vec<mdoc_pii::Detection>, mdoc_detect::DetectError> {
    match *TEST_SCAN.lock().unwrap() {
        Some(scan) => Ok(scan(text)),
        None => mdoc_detect::scan_rules(text),
    }
}
