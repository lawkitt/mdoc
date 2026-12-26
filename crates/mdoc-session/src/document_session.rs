//! `DocumentSession`: one document on a phone, from intake to the AI and back.
//! Import and OCR through `mdoc_import`, scans through `mdoc_detect`, what is
//! decided about its names through [`OpenDocument`], with the undo line that a
//! desktop's editor has, typing in edit mode, Copy for AI and Share, and its
//! place in the Vault. Long jobs report their stage to the platform and stop
//! when it cancels; the platform runs them off its main thread.
mod actions;
mod handoff;
mod intake;
mod line;
mod notes;
mod origin;
mod resume;
mod saving;
mod scanning;
mod selection;
mod snapshot;
mod typing;
mod words;

use crate::{
    CoreError, ReviewError,
    open::{Looked, OpenDocument, ToScan, Why},
    setup::{DetectorPaths, OcrPaths},
    text::TextRange,
    vault::Vault,
};
pub use actions::{ProposedName, ReviewAction, Scope, SessionInfo, occurrences};
pub use handoff::{HandOff, NotReady};
#[cfg(test)]
pub(crate) use intake::BEFORE_KEEPING;
pub(crate) use intake::Source;
pub use intake::image_without_metadata;
pub use line::StepKind;
use mdoc_pii::{
    Detection,
    rules::{Number, Refused},
};
use mdoc_vault::VaultError;
pub use origin::{DocumentOrigin, first_line_title};
pub use resume::{discard_kept_images, discard_kept_import};
pub use saving::SavedDocument;
pub use scanning::Thermal;
pub(crate) use scanning::{PhoneScan, check_free_memory};
pub use selection::{HandCopy, SelectionCheck, SelectionReplaced};
pub use snapshot::{
    Category, CategoryChoice, ChangeInText, DocumentPhase, HistoryStep, IdentityRow, LinkHint,
    Mention, MentionState, ReviewSnapshot,
};
use std::{
    collections::HashSet,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};
pub use typing::Typed;
pub use words::{FixWordsDraft, WordsTarget};

/// Where a long job is; the platform shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobStage {
    Reading,
    Converting,
    /// OCR: loading the models, then recognizing every page.
    Recognizing,
    Scanning,
    /// A scan paused while the phone is at the critical thermal state.
    CoolingDown,
}

/// The platform's view of a long job, and of the device conditions a scan
/// depends on. Called on the job's thread.
pub trait JobProgress: Send + Sync {
    fn stage(&self, stage: JobStage);
    /// How far the current stage is: `done` of `total` units (the
    /// detector's windows while scanning, pages while recognizing). A phone
    /// shows it and passes it to the system, which stops a background job
    /// that reports none.
    fn advanced(&self, done: u64, total: u64);
    /// A scan's estimate of the seconds it has left.
    fn remaining(&self, seconds: u64);
    /// The device's thermal state, asked between a scan's windows.
    fn thermal(&self) -> Thermal;
    /// Bytes the app may still allocate, asked when a scan starts (iOS
    /// `os_proc_available_memory`, Android `ActivityManager.MemoryInfo`);
    /// `None` where the platform cannot tell, such as the Simulator.
    fn free_memory(&self) -> Option<u64>;
}

/// How to import a file.
#[derive(Clone, Default, PartialEq)]
pub struct ImportOptions {
    /// Recognize pages without a text layer, and images, with these.
    pub ocr: Option<OcrPaths>,
    /// Take a PDF's text layer only, skipping pages that need OCR.
    pub native_text_only: bool,
    /// A locked DOCX's or PDF's password, for this import only: never kept,
    /// and wiped once the import returns.
    pub password: Option<String>,
}

/// Never the password.
impl std::fmt::Debug for ImportOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportOptions")
            .field("ocr", &self.ocr)
            .field("native_text_only", &self.native_text_only)
            .field("password", &self.password.as_ref().map(|_| ".."))
            .finish()
    }
}

impl ImportOptions {
    /// Moves the password out into one that wipes itself when dropped.
    fn take_password(&mut self) -> Option<mdoc_import::import::Password> {
        self.password.take().map(mdoc_import::import::Password::new)
    }
}

/// A candidate found by something other than the core's scan: the parity
/// suites inject them, as the desktop's tests do.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub range: TextRange,
    pub category: Category,
    pub score: f32,
}

struct Document {
    title: String,
    note: intake::ImportNote,
    open: OpenDocument,
    /// What Undo and Redo reach.
    line: line::Line,
    /// What the view may still show, after others changed the text.
    shown: Option<typing::Shown>,
    /// An import hands these bytes to the open iOS document. They are never
    /// part of a saved document or a snapshot.
    #[cfg(not(target_os = "android"))]
    unlocked_docx: Option<mdoc_import::import::Source>,
    /// Its Project's Always and Never lists.
    lists: mdoc_store::lists::Lists,
    /// The kinds of names its Project does not look for.
    skip: HashSet<mdoc_pii::Category>,
    /// Merge hints the user dismissed, here and in its Project.
    dismissed: Vec<(Number, Number)>,
    /// Bumped when an import replaces the document, so a late scan of the
    /// one before cannot land on it.
    generation: u64,
    /// How it began, when that matters later: a new document is named
    /// after its first line, the sample restores.
    origin: DocumentOrigin,
    /// The first line's title a new document last took
    /// (`follow_first_line_in_vault`), so an unchanged line renames nothing.
    followed: Option<String>,
    /// The file family it came from, which its record says.
    source_kind: mdoc_vault::SourceKind,
    /// What its first save keeps as its Source Original; gone once kept.
    source: Option<Arc<intake::Source>>,
    /// The Project its first save puts it in.
    joins: Option<String>,
    /// What its record has beside the text; none before its first save.
    stored: Option<saving::About>,
    /// Its record still says that its original waits to be converted.
    unconverted: bool,
    /// Somebody saved it, so later changes are saved too.
    save_asked: bool,
    /// The user's private notes, as typed (`set_notes`): saved with the
    /// document, never in Copy for AI or Share.
    notes: String,
    /// The AI Reply it was promoted from, as its record says.
    from_reply: Option<String>,
    /// Nothing looked for names in all of it yet: on a phone that finds none,
    /// its next save runs the rules over it first (item 48).
    rules_owed: bool,
    /// What the last Replace left in the text.
    refused: Option<ChangeInText>,
}

pub struct DocumentSession {
    vault: Arc<Vault>,
    document: Mutex<Option<Document>>,
    job: Mutex<Jobs>,
    generation: Mutex<u64>,
    /// One save at a time, and nothing that moves or renames the document
    /// meanwhile. Taken before the document's lock, never while holding it.
    saving: Mutex<()>,
    /// This phone finds no names (`set_no_name_finder`).
    by_hand: AtomicBool,
}

/// The session's jobs, one at a time: a new job stops the one before. Its
/// lock is held only for a moment, never across a job's work nor while
/// waiting for another lock, so `cancel`, `cancel_job` and `next_job`
/// return at once from any thread.
#[derive(Default)]
struct Jobs {
    /// The latest job's cancel flag.
    flag: Arc<AtomicBool>,
    /// Bumped by every job, so a job that ends knows whether it is the latest.
    id: u64,
    /// The latest job has not ended.
    running: bool,
    /// `cancel_job` named the next job before it started: it starts
    /// cancelled.
    pending: Option<u64>,
}

/// A running job's cancel flag; dropping it ends the job.
struct Job<'a> {
    session: &'a DocumentSession,
    id: u64,
    flag: Arc<AtomicBool>,
}

impl std::ops::Deref for Job<'_> {
    type Target = Arc<AtomicBool>;
    fn deref(&self) -> &Arc<AtomicBool> {
        &self.flag
    }
}

impl Drop for Job<'_> {
    fn drop(&mut self) {
        let mut jobs = self.session.lock_job();
        if jobs.id == self.id {
            jobs.running = false;
        }
    }
}

impl DocumentSession {
    /// A session whose document lives in `vault`.
    pub fn new(vault: Arc<Vault>) -> Arc<Self> {
        Arc::new(Self {
            vault,
            document: Mutex::new(None),
            job: Mutex::new(Jobs::default()),
            generation: Mutex::new(0),
            saving: Mutex::new(()),
            by_hand: AtomicBool::new(false),
        })
    }

    /// Import `path`: PDF, DOCX (in-process) and the other formats desktop
    /// opens, Markdown and plain text as they are, and JPEG images (camera
    /// scans, photos) through OCR. A PDF with pages that need OCR fails with
    /// `CoreError::NeedsOcr` unless `options` say how to treat them; a
    /// locked DOCX or PDF, with `CoreError::NeedsPassword` or
    /// `WrongPassword` until `options` carry its password.
    pub fn import_file(
        &self,
        path: String,
        mut options: ImportOptions,
        progress: Option<Box<dyn JobProgress>>,
    ) -> Result<ReviewSnapshot, CoreError> {
        let cancel = self.start_job();
        let password = options.take_password();
        let imported = intake::import_file(
            std::path::Path::new(&path),
            &options,
            password.as_ref(),
            &cancel,
            progress.as_deref(),
            None,
        )?;
        self.open(imported, &cancel, DocumentOrigin::Ordinary, None)
    }

    /// Pasted or shared text, taken as Markdown.
    pub fn import_text(&self, text: String, title: String) -> Result<ReviewSnapshot, CoreError> {
        self.import_text_as(text, title, DocumentOrigin::Ordinary)
    }

    /// `import_text` for a document that begins in mdoc: a new
    /// document (`DocumentOrigin::New`, its text empty) is named after its
    /// first line until renamed and is discarded when left empty; the
    /// sample (`DocumentOrigin::Sample`) is the one Try a sample restores.
    /// The origin is kept with the document from its first save.
    pub fn import_text_as(
        &self,
        text: String,
        title: String,
        origin: DocumentOrigin,
    ) -> Result<ReviewSnapshot, CoreError> {
        let cancel = self.start_job();
        let imported = intake::Imported {
            title,
            markdown: text,
            source_kind: mdoc_vault::SourceKind::Text,
            source: None,
            note: intake::ImportNote::default(),
            kept: None,
            #[cfg(not(target_os = "android"))]
            unlocked_docx: None,
        };
        self.open(imported, &cancel, origin, None)
    }

    /// Stop the running import or scan; it fails with `CoreError::Cancelled`
    /// at its next checkpoint (model loads and native calls finish first).
    /// With no job running it does nothing, so a cancel that comes late
    /// never stops a later job; to stop a job that may not have started
    /// yet, use `cancel_job(next_job())`.
    pub fn cancel(&self) {
        let jobs = self.lock_job();
        if jobs.running {
            jobs.flag.store(true, Ordering::Relaxed);
        }
    }

    /// The id the next job (import, open or scan) gets: take it just
    /// before the call, and `cancel_job` stops that job whenever the cancel
    /// comes, before it starts or while it runs (#680).
    pub fn next_job(&self) -> u64 {
        self.lock_job().id + 1
    }

    /// Stop job `job` (`next_job`): the running one now, the next one as
    /// it starts; one that ended, or a later one, is left alone.
    pub fn cancel_job(&self, job: u64) {
        let mut jobs = self.lock_job();
        if job == jobs.id && jobs.running {
            jobs.flag.store(true, Ordering::Relaxed);
        } else if job == jobs.id + 1 {
            jobs.pending = Some(job);
        }
    }

    pub fn snapshot(&self) -> Result<ReviewSnapshot, CoreError> {
        let mut guard = self.lock_document();
        Ok(guard.as_mut().ok_or_else(no_document)?.snapshot())
    }

    /// Minutes a scan of this document takes on this device, rounded, for
    /// "About N minutes on this phone" before a scan expected to take more
    /// than about a minute. `None` for a shorter scan, or before the
    /// device's timed run.
    pub fn scan_estimate(&self, detector: DetectorPaths) -> Option<u32> {
        let chars = {
            let document = self.lock_document();
            document.as_ref()?.open.text().chars().count()
        };
        detector.speed?.shown_minutes(chars)
    }

    /// Scan for candidates: the GLiNER2 detector and the structured rules.
    /// Without `detector` the rules run alone: only UI tests seed candidates
    /// that way, since below the detector floor the apps offer no Find
    /// names. A detector scan has no fixed deadline: it stops
    /// only after a minute without progress, refuses to start without
    /// enough free memory, reports the time it has left and pauses while
    /// the phone is too hot. The review stays usable meanwhile; a change of
    /// the text discards the scan's result, as an edit does on desktop.
    pub fn scan(
        &self,
        detector: Option<DetectorPaths>,
        progress: Option<Box<dyn JobProgress>>,
    ) -> Result<ReviewSnapshot, CoreError> {
        let whole = |document: &mut Document| Some(document.open.whole());
        self.scan_for(
            whole,
            detector.as_ref(),
            progress.as_deref(),
            Looked::Through,
        )
    }

    /// At Done, after `end_typing`, and before Copy for AI or Share if the
    /// snapshot's `edits_unscanned` says so: what was typed since it was
    /// scanned is scanned as a fresh document is, by the name finder with
    /// `detector`, or by the rules alone without one, which on a phone that
    /// finds no names leaves them to the user. A new name becomes a proposal.
    /// The text changing meanwhile leaves it all for the next call.
    pub fn scan_edits(
        &self,
        detector: Option<DetectorPaths>,
        progress: Option<Box<dyn JobProgress>>,
    ) -> Result<ReviewSnapshot, CoreError> {
        let looked = match detector.is_none() && self.by_hand.load(Ordering::Relaxed) {
            true => Looked::ForPatterns,
            false => Looked::Through,
        };
        let edited = |document: &mut Document| match document.open.is_looked_through() {
            true => document.open.to_scan(),
            false => None,
        };
        match self.scan_for(edited, detector.as_ref(), progress.as_deref(), looked) {
            Err(CoreError::Review { .. }) => self.snapshot(),
            scanned => scanned,
        }
    }

    /// The structured rules alone (an email address, a link, a tax or
    /// insurance number), proposed as a scan's finds are, on a phone that
    /// has not downloaded its name finder (#1153). Unlike `scan` it leaves
    /// the document unscanned: no names were looked for.
    pub fn propose_rules(&self) -> Result<ReviewSnapshot, CoreError> {
        self.find_patterns()?;
        self.snapshot()
    }

    /// Candidates found elsewhere, taken as a scan's are.
    pub fn add_candidates(&self, candidates: Vec<Candidate>) -> Result<ReviewSnapshot, CoreError> {
        let found = candidates.into_iter();
        let found = found.map(|c| detection(span(c.range), c.category, c.score));
        self.take_all(found.collect())
    }

    /// Scans what `pick` takes of the document, off its lock.
    fn scan_for(
        &self,
        pick: impl FnOnce(&mut Document) -> Option<ToScan>,
        detector: Option<&DetectorPaths>,
        progress: Option<&dyn JobProgress>,
        looked: Looked,
    ) -> Result<ReviewSnapshot, CoreError> {
        let (scan, generation) = {
            let mut guard = self.lock_document();
            let document = guard.as_mut().ok_or_else(no_document)?;
            document.read_lists(self.vault.store());
            match pick(document) {
                Some(scan) => (scan, document.generation),
                None => return Ok(document.snapshot()),
            }
        };
        let cancel = self.start_job();
        if let Some(progress) = progress {
            progress.stage(JobStage::Scanning);
        }
        let detections = match detector {
            Some(paths) => {
                scanning::check_free_memory(progress)?;
                mdoc_detect::scan_at(
                    &scan.text,
                    &cancel,
                    std::path::Path::new(&paths.model),
                    std::path::Path::new(&paths.onnx),
                    &mdoc_store::settings::PiiConfig::default(),
                    mdoc_detect::ScanLimit::PHONE,
                    &scanning::PhoneScan::new(progress, paths.speed),
                )?
                .0
            }
            None => mdoc_detect::scan_rules(&scan.text)?,
        };
        if cancel.load(Ordering::Relaxed) {
            return Err(CoreError::Cancelled);
        }
        self.take_found(generation, &scan, detections, looked)?;
        self.snapshot()
    }

    fn find_patterns(&self) -> Result<(), CoreError> {
        let (scan, generation) =
            self.read_document(|document| (document.open.whole(), document.generation))?;
        let found = mdoc_detect::scan_rules(&scan.text)?;
        self.take_found(generation, &scan, found, Looked::ForPatterns)
    }

    /// `found` in all of the text, as a scan's.
    fn take_all(&self, found: Vec<Detection>) -> Result<ReviewSnapshot, CoreError> {
        let (scan, generation) =
            self.read_document(|document| (document.open.whole(), document.generation))?;
        self.take_found(generation, &scan, found, Looked::Through)?;
        self.snapshot()
    }

    /// Takes what a scan found, read without holding the document: again where
    /// something was decided meanwhile, refused where the text changed.
    fn take_found(
        &self,
        generation: u64,
        scan: &ToScan,
        found: Vec<Detection>,
        looked: Looked,
    ) -> Result<(), CoreError> {
        let changed = || CoreError::review("The document changed during the scan. Scan it again.");
        loop {
            let (look, lists, skip) = {
                let guard = self.lock_document();
                let document = guard.as_ref().filter(|one| one.generation == generation);
                let document = document.ok_or_else(changed)?;
                (
                    document.open.look(),
                    document.lists.clone(),
                    document.skip.clone(),
                )
            };
            let read = look.read(scan, found.clone(), looked, &lists, &skip);
            let scanned = read.ok_or_else(changed)?;
            let mut guard = self.lock_document();
            let document = guard.as_mut().filter(|one| one.generation == generation);
            let document = document.ok_or_else(changed)?;
            if document.open.take_scan(scanned) {
                document.rules_owed = false;
                return Ok(());
            }
        }
    }
}

fn detection(range: std::ops::Range<usize>, category: Category, score: f32) -> Detection {
    Detection {
        range,
        category: category.into(),
        score,
        recognizer: mdoc_pii::Recognizer::Model,
    }
}

/// What a document opened from the Vault brings.
struct Opened {
    open: OpenDocument,
    stored: Option<saving::About>,
    from_reply: Option<String>,
}

#[cfg(not(target_os = "android"))]
impl DocumentSession {
    /// Hand the import's unlock to the open document. The iOS library can
    /// keep a session after its screen is closed, so the session lets go.
    pub fn take_unlocked_docx(&self) -> Option<mdoc_import::import::Source> {
        self.lock_document().as_mut()?.unlocked_docx.take()
    }
}

impl DocumentSession {
    /// Make `imported` the session's document, unless its job was
    /// cancelled or a newer job started: then the current one stays. The
    /// document is built first, with no lock held: the job lock is only
    /// ever held for a moment, so `cancel` from the platform's main thread
    /// never waits on a job's work.
    fn open(
        &self,
        imported: intake::Imported,
        cancel: &Job,
        origin: DocumentOrigin,
        opened: Option<Opened>,
    ) -> Result<ReviewSnapshot, CoreError> {
        let generation = {
            let mut generation = self.generation.lock().unwrap_or_else(|e| e.into_inner());
            *generation += 1;
            *generation
        };
        let imported_kept = imported.kept;
        let (open, stored, from_reply) = match opened {
            Some(opened) => (opened.open, opened.stored, opened.from_reply),
            None => (OpenDocument::new(imported.markdown), None, None),
        };
        let mut document = Document {
            title: imported.title,
            note: imported.note,
            line: line::Line::default(),
            shown: None,
            #[cfg(not(target_os = "android"))]
            unlocked_docx: imported.unlocked_docx,
            lists: Default::default(),
            skip: HashSet::new(),
            dismissed: Vec::new(),
            generation,
            origin,
            followed: None,
            source_kind: imported.source_kind,
            source: imported.source.map(Arc::new),
            joins: None,
            notes: (stored.as_ref()).map_or_else(String::new, |about| about.notes.clone()),
            save_asked: stored.is_some(),
            stored,
            unconverted: false,
            from_reply,
            rules_owed: open.needs_scan(),
            refused: None,
            open,
        };
        document.start_afresh();
        document.read_lists(self.vault.store());
        let snapshot = document.snapshot();
        // The document lock, then the job's check: a newer job that starts
        // after the check opens its document after this one, in this order.
        let mut slot = self.lock_document();
        {
            let jobs = self.lock_job();
            if jobs.id != cancel.id || cancel.load(Ordering::Relaxed) {
                return Err(CoreError::Cancelled);
            }
        }
        *slot = Some(document);
        drop(slot);
        // Taken: an import rejected before this point keeps its OCR pages.
        if let Some(kept) = imported_kept {
            kept.remove();
        }
        Ok(snapshot)
    }

    /// A new job: the one before stops at its next checkpoint, and a
    /// `cancel_job` that named this one before it started stops it.
    fn start_job(&self) -> Job<'_> {
        let mut jobs = self.lock_job();
        jobs.flag.store(true, Ordering::Relaxed);
        jobs.id += 1;
        let cancelled = jobs.pending.take() == Some(jobs.id);
        jobs.flag = Arc::new(AtomicBool::new(cancelled));
        jobs.running = true;
        Job {
            session: self,
            id: jobs.id,
            flag: jobs.flag.clone(),
        }
    }

    fn lock_job(&self) -> MutexGuard<'_, Jobs> {
        self.job.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_document(&self) -> MutexGuard<'_, Option<Document>> {
        self.document.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn read_document<R>(&self, read: impl FnOnce(&Document) -> R) -> Result<R, CoreError> {
        let guard = self.lock_document();
        Ok(read(guard.as_ref().ok_or_else(no_document)?))
    }
}

#[cfg(test)]
impl DocumentSession {
    /// Make `source` what the open document's first save keeps, as an import
    /// would: for sources a test cannot import without OCR.
    pub(crate) fn keep_as_original(&self, source: intake::Source) {
        if let Some(document) = self.lock_document().as_mut() {
            document.source = Some(Arc::new(source));
        }
    }
}

/// Why the rules refuse something, in the app's words where it has them.
fn refused(refused: Refused) -> ReviewError {
    let message = match refused {
        Refused::Missing => return ReviewError::NotFound,
        Refused::NoLabel => return ReviewError::NoLabel,
        Refused::KnownWord => return ReviewError::KnownWord,
        // [`DocumentSession::review`] says which words.
        Refused::InText(cause) => {
            let wording = String::new();
            return ReviewError::NotReady {
                why: NotReady::ChangeInText { wording, cause },
            };
        }
        Refused::NotTwoAlike => "Only two different names of one category can be the same.",
        Refused::NoNumber => "This device has no numbers left for new aliases.",
        Refused::NameLost => "A name of this document is missing in the Vault.",
        Refused::Undecided | Refused::Kept | Refused::NeedsScan | Refused::LabelSaysName(_) => {
            "Decide the names in this document first."
        }
    };
    ReviewError::Refused {
        message: message.into(),
    }
}

fn declined(why: Why) -> ReviewError {
    match why {
        Why::Refused(why) => refused(why),
        Why::Elsewhere => ReviewError::ChangedElsewhere,
        Why::NotStored => ReviewError::Refused {
            message: why.to_string(),
        },
        Why::Vault(error @ VaultError::Io(_)) => ReviewError::Storage {
            message: error.to_string(),
        },
        Why::Vault(error) => saving::changed_elsewhere(error).into(),
    }
}

fn no_document() -> CoreError {
    CoreError::invalid("Import a document first.")
}

fn span(range: TextRange) -> std::ops::Range<usize> {
    range.start as usize..range.end as usize
}

#[cfg(test)]
mod tests;
