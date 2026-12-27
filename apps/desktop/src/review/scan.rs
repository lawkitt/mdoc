//! Scanning a document for names: each scan job, fixed when it starts, and
//! the check that the text and settings it ran on are still current.
use crate::document::DocumentView;
use gpui::Context;
use mdoc_pii::Category;
use mdoc_session::open::{Look, Looked, ToScan};
use mdoc_store::{lists::Lists, settings};
use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

#[cfg(test)]
thread_local! {
    /// Tests: scans start without running the detector; the test ends
    /// each with [`DocumentView::finish_scan`].
    static HOLD_SCANS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A scan only proposes candidates; Apply edits the document explicitly.
pub(super) struct ScanJob {
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) revision: u64,
    pub(super) generation: u64,
    pub(super) config: settings::PiiConfig,
    pub(super) progress: Arc<ScanCount>,
}

/// The running scan's model windows, done and in all, for the toolbar's
/// count (#309). The scanning thread writes it; each frame reads it. One
/// word, so a frame never reads a count from one report and a total from
/// another. No windows yet: the scan has not split the source.
#[derive(Default)]
pub(super) struct ScanCount(AtomicU64);

impl ScanCount {
    pub(super) fn set(&self, done: usize, windows: usize) {
        let pack = |n: usize| u32::try_from(n).unwrap_or(u32::MAX) as u64;
        self.0
            .store(pack(done) << 32 | pack(windows), Ordering::Relaxed);
    }
    /// `(done, windows)`.
    pub(super) fn get(&self) -> (usize, usize) {
        let word = self.0.load(Ordering::Relaxed);
        ((word >> 32) as usize, (word & u64::from(u32::MAX)) as usize)
    }
}

impl DocumentView {
    /// Whether scans follow a Project: the tab's, or the one its document is
    /// about to be made in.
    fn in_project(&self) -> bool {
        self.project.link().is_some()
            || self.pii.open.id().is_none() && self.project.starts_in.is_some()
    }
    /// Categories this tab's scans skip: its Project's list once it joined one,
    /// otherwise the Settings default.
    pub(crate) fn scan_skip(&self) -> HashSet<Category> {
        if self.in_project() {
            return self.project.skip().clone();
        }
        self.preferences
            .borrow()
            .current
            .as_ref()
            .map(|p| p.categories.skipped())
            .unwrap_or_default()
    }
    /// The lists this tab's scans use: its Project's over the
    /// user-wide ones of Settings › Detection, or those alone outside a
    /// Project.
    pub(crate) fn scan_lists(&self, cx: &gpui::App) -> Lists {
        let panel = self.model_panel.read(cx);
        Lists::effective(
            (self.in_project()).then(|| self.project.lists()),
            panel.user_lists(),
        )
    }
    /// Settings › Detection stopped detecting `categories`. A tab
    /// without a Project drops their unapplied scan proposals; applied
    /// replacements and manual additions stay. Members follow their Project.
    pub(crate) fn default_categories_unticked(
        &mut self,
        categories: &HashSet<Category>,
        cx: &mut Context<Self>,
    ) {
        if self.project.link().is_some() {
            return;
        }
        let categories: Vec<_> = categories.iter().copied().collect();
        self.change(cx, |open| open.drop_finds(&categories));
        self.schedule_autosave(cx);
    }
    /// It entered the AI project (#1164 Decision 5): scan it, as
    /// Pseudonymize does, unless it was scanned already, is scanning, has
    /// no text yet, or the model isn't set up (no setup card appears by
    /// itself). The scan only proposes. Whether it started.
    pub(crate) fn scan_on_entry(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.can_copy_markdown() || self.pii.scanning() || self.pii.open.is_looked_through() {
            return false;
        }
        let model = match self.preferences.borrow().snapshot() {
            Ok(preferences) => settings::Model::Pii(preferences.pseudonymization.model),
            Err(_) => return false,
        };
        if !mdoc_detect::SUPPORTED || self.model_panel.read(cx).needs_setup(model) {
            return false;
        }
        self.start_pii_scan(cx);
        self.pii.scanning()
    }

    /// Tests: from now on on this thread, scans start without running the
    /// detector (`hold`), or as they do in the app.
    #[cfg(test)]
    pub(crate) fn hold_scans(hold: bool) {
        HOLD_SCANS.set(hold);
    }

    pub(crate) fn start_pii_scan(&mut self, cx: &mut Context<Self>) {
        if !self.can_copy_markdown() {
            return;
        }
        self.pii.cancel();
        self.pii.error = None;
        self.pii.dismiss_popup();
        self.pii.reviewing = true;
        self.pii.mapping.begin_review();
        let editor = self.editor.read(cx);
        let revision = editor.revision();
        let config = match self.preferences.borrow().snapshot() {
            Ok(p) => p.pseudonymization,
            Err(e) => {
                self.pii.error = Some(e.to_string());
                cx.notify();
                return;
            }
        };
        // Never start a scan that cannot load its model: ask first.
        if mdoc_detect::SUPPORTED
            && self
                .model_panel
                .read(cx)
                .needs_setup(settings::Model::Pii(config.model))
        {
            self.pii.setup = true;
            cx.notify();
            return;
        }
        self.pii.setup = false;
        let generation = self.pii.generation;
        let identity = self.session.generation;
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(ScanCount::default());
        let scan = self.pii.open.whole();
        self.pii.scan_started = std::time::Instant::now();
        self.pii.job = Some(ScanJob {
            cancel: cancel.clone(),
            revision,
            generation,
            config: config.clone(),
            progress: progress.clone(),
        });
        // Tests that hold scans end them with their own detections.
        #[cfg(test)]
        if HOLD_SCANS.get() {
            cx.notify();
            return;
        }
        let task = cx.background_executor().spawn(async move {
            let found =
                mdoc_detect::scan_config_with_progress(&scan.text, &cancel, &config, &|p| {
                    progress.set(p.done, p.windows)
                });
            (scan, found.map_err(|e| e.to_string()))
        });
        cx.spawn(async move |this, cx| {
            let (scan, found) = task.await;
            let _ = this.update(cx, |this, cx| {
                this.complete_pii_scan((generation, identity, revision), scan, found, cx)
            });
        })
        .detach();
        cx.notify();
    }
    /// Find names over the whole text, landing `found` as the detector's.
    #[cfg(test)]
    pub(crate) fn scan_finding(&mut self, found: Vec<mdoc_pii::Detection>, cx: &mut Context<Self>) {
        let revision = self.editor.read(cx).revision();
        let (generation, identity) = (self.pii.generation, self.session.generation);
        self.pii.reviewing = true;
        self.pii.job = Some(ScanJob {
            cancel: Arc::new(AtomicBool::new(false)),
            revision,
            generation,
            config: settings::PiiConfig::default(),
            progress: Default::default(),
        });
        let scan = self.pii.open.whole();
        self.complete_pii_scan((generation, identity, revision), scan, Ok(found), cx);
    }
    pub(super) fn complete_pii_scan(
        &mut self,
        (generation, identity, revision): (u64, u64, u64),
        scan: ToScan,
        found: Result<Vec<mdoc_pii::Detection>, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(job) = &self.pii.job else {
            return;
        };
        if job.generation != generation
            || job.revision != revision
            || self.session.generation != identity
            || self.editor.read(cx).revision() != revision
            || job.cancel.load(Ordering::Relaxed)
        {
            return;
        }
        let config = job.config.clone();
        self.pii.job = None;
        self.pii.mapping.show();
        match found {
            Ok(found) => {
                self.pii.error = None;
                self.model_panel.update(cx, |panel, cx| {
                    let model = settings::Model::Pii(config.model);
                    panel.statuses[crate::settings::Panel::index(model)] =
                        crate::settings::Status::Ready;
                    cx.notify();
                });
                self.take_scan(&scan, found, cx);
            }
            Err(error) => {
                self.pii.error = Some(error);
            }
        }
        // A selection made before or during the scan may now qualify for
        // Replace, even when the scan failed.
        self.sync_selection_action(cx);
        cx.notify();
    }

    /// The document takes what was `found` in `scan`'s text: with its Project's
    /// lists, or the user's, and without the categories switched off.
    pub(super) fn take_scan(
        &mut self,
        scan: &ToScan,
        found: Vec<mdoc_pii::Detection>,
        cx: &mut Context<Self>,
    ) -> bool {
        let (lists, skip) = (self.scan_lists(cx), self.scan_skip());
        let read = |look: Look| look.read(scan, found, Looked::Through, &lists, &skip);
        let taken = self.change(cx, |open| {
            read(open.look()).is_some_and(|scanned| open.take_scan(scanned))
        });
        if taken {
            self.schedule_autosave(cx);
            self.fade_in_candidates(cx);
        }
        taken
    }
}

#[cfg(any(
    test,
    all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    )
))]
impl DocumentView {
    /// As if a scan of all of it had just found `found`.
    pub(crate) fn scan_found(&mut self, found: Vec<mdoc_pii::Detection>, cx: &mut Context<Self>) {
        let scan = self.pii.open.whole();
        self.pii.reviewing = true;
        assert!(
            self.take_scan(&scan, found, cx),
            "the text is the scanned one"
        );
    }

    /// As if a scan had found `names` wherever the text says them.
    pub(crate) fn scan_names(
        &mut self,
        names: &[(&str, mdoc_pii::Category)],
        cx: &mut Context<Self>,
    ) {
        let found = finds(self.pii.open.text(), names);
        self.scan_found(found, cx);
    }
}

/// `names` wherever `text` says them, as the name finder tells them.
#[cfg(any(
    test,
    all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    )
))]
pub(crate) fn finds(text: &str, names: &[(&str, mdoc_pii::Category)]) -> Vec<mdoc_pii::Detection> {
    let mut found: Vec<_> = (names.iter())
        .flat_map(|(name, category)| {
            (text.match_indices(name)).map(|(at, _)| mdoc_pii::Detection {
                range: at..at + name.len(),
                category: *category,
                score: 1.,
                recognizer: mdoc_pii::Recognizer::Model,
            })
        })
        .collect();
    found.sort_by_key(|one| one.range.start);
    found
}

/// As if a scan of all of `open` had just found `names`.
#[cfg(test)]
pub(crate) fn scanned(open: &mut mdoc_session::open::OpenDocument, names: &[(&str, Category)]) {
    use mdoc_session::open::Looked;
    let whole = open.whole();
    let found = finds(&whole.text, names);
    let (look, none) = (open.look(), Default::default());
    let scanned = look.read(&whole, found, Looked::Through, &none, &Default::default());
    assert!(open.take_scan(scanned.unwrap()));
    open.asks();
}
