//! The bindings of the core's `DocumentSession` (`mdoc_session::document_session`):
//! its records as remote types, and the object the platform holds.
use crate::{
    CoreError, ReviewError,
    setup::{DetectorPaths, OcrPaths},
    text::{EditorEdit, TextRange},
    vault::{DocumentMove, DocumentSourceKind, Vault},
};
use mdoc_session::DocumentSession as CoreDocumentSession;
pub use mdoc_session::{
    Candidate, Category, CategoryChoice, ChangeInText, DocumentOrigin, DocumentPhase,
    FixWordsDraft, HandCopy, HandOff, HistoryStep, IdentityRow, ImportOptions, InTextCause,
    JobStage, LinkHint, Mention, MentionState, NotReady, ProposedName, ReviewAction,
    ReviewSnapshot, SavedDocument, Scope, SelectionCheck, SelectionReplaced, SessionInfo, StepKind,
    Thermal, Typed, WordsTarget,
};
use std::sync::Arc;

/// One open document, from intake to the AI and back: the core's
/// `DocumentSession`.
#[derive(uniffi::Object)]
pub struct DocumentSession(pub(crate) Arc<CoreDocumentSession>);

/// Where a long job is; the platform shows it.
#[uniffi::remote(Enum)]
pub enum JobStage {
    Reading,
    Converting,
    /// OCR: loading the models, then recognizing every page.
    Recognizing,
    Scanning,
    /// A scan paused while the phone is at the critical thermal state.
    CoolingDown,
}

/// How to import a file.
#[uniffi::remote(Record)]
pub struct ImportOptions {
    /// Recognize pages without a text layer, and images, with these.
    pub ocr: Option<OcrPaths>,
    /// Take a PDF's text layer only, skipping pages that need OCR.
    pub native_text_only: bool,
    /// A locked DOCX's or PDF's password, for this import only: never kept,
    /// and wiped once the import returns.
    #[uniffi(default = None)]
    pub password: Option<String>,
}

/// A candidate found by something other than the core's scan: the parity
/// suites inject them, as the desktop's tests do.
#[uniffi::remote(Record)]
pub struct Candidate {
    pub range: TextRange,
    pub category: Category,
    pub score: f32,
}

/// One review action. Mentions are named by `Mention::id`, identities by
/// `IdentityRow::id`.
#[uniffi::remote(Enum)]
pub enum ReviewAction {
    Replace {
        mention: u64,
        scope: Scope,
    },
    Keep {
        mention: u64,
        scope: Scope,
    },
    /// Not a name: the mark, or every mark of its identity, comes off with no
    /// trace; replaced text returns first.
    NotAName {
        mention: u64,
        scope: Scope,
    },
    /// Every proposal, but for a known name that may be an ordinary word or
    /// an amount where it stands, and one that no alias can replace.
    ReplaceAll,
    /// Selected text as a proposal, wherever else it stands too; no
    /// `category`: the core's guess.
    Mark {
        range: TextRange,
        category: Option<Category>,
    },
    /// Fix the words: the mention takes `words`, a range of its draft
    /// (`DocumentSession::fix_words_draft`, where a replaced mention shows its
    /// original).
    FixWords {
        mention: u64,
        words: TextRange,
    },
    /// The label before the name's number.
    Rename {
        mention: u64,
        scope: Scope,
        label: String,
    },
    SetCategory {
        mention: u64,
        scope: Scope,
        category: Category,
    },
    SameAs {
        mention: u64,
        scope: Scope,
        target: String,
    },
    NewAlias {
        mention: u64,
    },
    /// Belongs to…: `owner`, a person or organization, owns contact or
    /// identifier `identity`; `None` clears it.
    SetOwner {
        identity: String,
        owner: Option<String>,
    },
    /// Same as… from a merge hint, or for whole identities: one step.
    Link {
        from: Vec<String>,
        into: String,
    },
    /// The mention's own name, which was combined into another, is itself
    /// again (`Mention::joined`).
    Separate {
        mention: u64,
    },
    /// × on a merge hint: hidden from now on, in the document's Project too.
    DismissHint {
        from: String,
        into: String,
    },
    /// Names the app knows (the sample document's), proposed wherever they
    /// occur, longest first, as a scan's are: the document counts as
    /// scanned after.
    ProposeNames {
        names: Vec<ProposedName>,
    },
    Undo,
    Redo,
}

/// A wording to propose, and its category.
#[uniffi::remote(Record)]
pub struct ProposedName {
    pub wording: String,
    pub category: Category,
}

/// What Copy for AI and Share send.
#[uniffi::remote(Record)]
pub struct HandOff {
    /// The alias-only note, then the document's text.
    pub text: String,
    /// The shared `.md` file's name, and so the share sheet's subject: a
    /// neutral "Document 3 – 2026-11-25.md", with nothing of the title, which
    /// may hold a name nobody reviewed (#1205).
    pub file_name: String,
}

/// Why a document may not leave for an AI.
#[uniffi::remote(Enum)]
pub enum NotReady {
    /// Not all of it was looked through for names.
    NotScanned,
    /// This many names are still to decide, at `proposals` places that Replace
    /// all takes.
    Undecided { names: u64, proposals: u64 },
    /// `wording`, a known name, stands where no alias can take its place: the
    /// user changes the text there.
    ChangeInText { wording: String, cause: InTextCause },
    /// `wording` was kept, which a Project's document may not.
    Kept { wording: String },
    /// The label of `alias` is a word of a known name.
    AliasIsAName { alias: String },
    /// A name of the document is not among those stored.
    NameLost,
    /// Marked "exclude from AI", which only a computer changes.
    ExcludedFromAi,
    /// Document `id` of its Project can't be read, so nobody knows its names.
    Unreadable { id: String },
}

/// What the session holds, without a snapshot.
#[uniffi::remote(Record)]
pub struct SessionInfo {
    pub title: String,
    /// Its record in the Vault, also when the first save made one and
    /// failed before its text was in it (#2040).
    pub vault_id: Option<String>,
    pub project_id: Option<String>,
    pub scanned: bool,
    pub phase: DocumentPhase,
    pub proposed: u64,
    /// How it began: a new document follows its first line, the sample
    /// restores.
    pub origin: DocumentOrigin,
}

/// What Hide name's callout or Fix the words' Hide «…» would hide: the
/// selection snapped to whole words and trimmed.
#[uniffi::remote(Record)]
pub struct WordsTarget {
    pub range: TextRange,
    pub wording: String,
    /// Hide as ›: a proposed wording's own category alone, else the core's
    /// guess first, then the others in picker order. Empty for Fix the
    /// words, which keeps the name's identity.
    pub categories: Vec<Category>,
}

/// What Fix the words shows while a name's words are fixed.
#[uniffi::remote(Record)]
pub struct FixWordsDraft {
    /// The review as it shows meanwhile: a replaced name has its original
    /// back in place of its alias, as a proposal; ranges index its text.
    pub snapshot: ReviewSnapshot,
    /// The name's words in `snapshot.text`: the handles start here.
    pub wording: TextRange,
    /// How far the handles reach: the paragraph or cell, up to Markdown
    /// formatting or another name's alias.
    pub bounds: TextRange,
}

/// How a document began, when it began in mdoc.
#[uniffi::remote(Enum)]
pub enum DocumentOrigin {
    /// Imported, pasted or scanned, or a new document the user renamed.
    #[default]
    Ordinary,
    /// New document: named after its first line until the user renames it;
    /// discarded when it is left empty.
    New,
    /// Try a sample's document, which Try a sample restores.
    Sample,
}

/// Where a decision or an identity change reaches (the review sheet's
/// scope chip).
#[uniffi::remote(Enum)]
pub enum Scope {
    /// Just this mention.
    This,
    /// Every mention of its identity.
    All,
}

/// What one undo step did, for the toast that names it.
#[uniffi::remote(Enum)]
pub enum StepKind {
    /// Replace, of one mention or of all of its name.
    Replace,
    /// Keep, of one mention or of all of its name.
    Keep,
    /// Replace all: every proposal in the document.
    ReplaceAll,
    /// A selection marked as a proposal.
    Mark,
    /// Replace in selection: the proposals in a selection copied by hand
    /// ("Replace N and copy").
    ReplaceSelection,
    Rename,
    Category,
    /// Same as…: a mention, or all of its name, given to another name.
    SameAs,
    /// A mention split off under an alias of its own.
    NewAlias,
    /// A run of typing in edit mode, coalesced as desktop's editor coalesces
    /// it.
    Typing,
    /// One edit-mode command: a toolbar or formatting-keyboard button, a
    /// hardware shortcut or the link sheet.
    Formatting,
    /// Fix the words: which words are the name's.
    FixWords,
    /// Not a name: marks taken off.
    NotAName,
}

/// What one typed edit did, for the edit view: small, since it comes back on
/// every keystroke (the full snapshot follows the typing pause).
#[uniffi::remote(Record)]
pub struct Typed {
    /// The edits left to make in the view, in order, outside its own Undo: an
    /// alias that was typed into goes whole, and one that others changed is
    /// another.
    pub edits: Vec<EditorEdit>,
    /// The revision of the view's text before it makes them: what is typed in
    /// that is still placed.
    pub view_revision: u64,
    /// The text's revision after them (`ReviewSnapshot::text_revision`).
    pub text_revision: u64,
    /// Its length in UTF-16 code units after them: the view compares it with
    /// its own, and takes the whole text again if they differ.
    pub utf16_len: u64,
    /// The edit started a new undo step rather than joining the last one.
    pub new_step: bool,
    /// An alias went with it: what stood there is a name no more.
    pub broke_alias: bool,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// The device's thermal state, in iOS's four steps. Android maps its
/// statuses onto them: none nominal, light fair, moderate and severe
/// serious, critical and worse critical.
#[uniffi::remote(Enum)]
pub enum Thermal {
    Nominal,
    Fair,
    Serious,
    Critical,
}

/// What a selection holds: its copy menu, and whether its copy is marked.
#[uniffi::remote(Enum)]
pub enum SelectionCheck {
    /// Scanned and unchanged since, and nothing in it is asked about: Copy,
    /// unmarked.
    Clean,
    /// Scanned, not clean; its copy is marked. With `proposals`, "Replace
    /// N and copy" (N = `proposals`), then "Copy with names"; without,
    /// "Copy with names" alone.
    NotClean {
        /// Proposals in it or across its edges that Replace all takes.
        proposals: u64,
        /// A paragraph it touches changed since it was scanned.
        changed_since_scan: bool,
        /// Names still written out once those are replaced: a proposal the
        /// user decides alone, or in a Project a Keep.
        known_names: u64,
    },
    /// Nobody looked through the document: "Copy with names" alone, marked.
    NeverScanned,
}

/// What `replace_selection` did.
#[uniffi::remote(Record)]
pub struct SelectionReplaced {
    pub snapshot: ReviewSnapshot,
    /// The selection in the snapshot's text, widened over a proposal
    /// across its edge so its alias is whole: what to copy, after asking
    /// `check_selection` of it again for the marking.
    pub range: TextRange,
    /// Proposals replaced; 0 made no undo step.
    pub replaced: u64,
}

/// A selection to put on the clipboard.
#[uniffi::remote(Record)]
pub struct HandCopy {
    pub text: String,
    /// Its copy is marked unless this is clean.
    pub check: SelectionCheck,
}

/// `mdoc_pii::Category`, as the platforms see it.
#[uniffi::remote(Enum)]
pub enum Category {
    Person,
    Organization,
    Email,
    Url,
    Phone,
    Address,
    Identity,
    Tax,
    Bank,
    CaseNumber,
    Date,
    Other,
}

#[uniffi::remote(Enum)]
pub enum MentionState {
    /// A candidate waiting for Replace or Keep.
    Proposed,
    /// Replaced: the text holds the alias.
    Replaced,
    /// Kept: the text holds the original.
    Kept,
}

/// One mention in the text, in source order.
#[uniffi::remote(Record)]
pub struct Mention {
    /// Byte range in `ReviewSnapshot::text`; transitions name mentions by it.
    pub range: TextRange,
    pub state: MentionState,
    /// The original wording; for a replaced mention, what the alias stands
    /// for, or the alias itself once its name was forgotten.
    pub original: String,
    /// The alias it has or gets; only its label for somebody new, and none for
    /// a kept mention.
    pub alias: Option<String>,
    pub category: Category,
    /// Its `IdentityRow::id`.
    pub identity: String,
    /// Its own name was combined into another, which it shows.
    pub joined: bool,
    /// The user put it under its name, which has other places too: the card
    /// starts with this one only.
    pub alone: bool,
    /// Stays the same across Replace, Keep, Undo and Redo; transitions by id
    /// take it. Typing before the mention changes it.
    pub id: u64,
}

/// Where a document's review stands, as lists and the review bar show it.
#[uniffi::remote(Enum)]
pub enum DocumentPhase {
    /// No scan, nor the user, looked through all of it.
    Unscanned,
    /// Scanned, with proposals waiting.
    Reviewing,
    /// Scanned, nothing waiting: ready for Copy for AI.
    Ready,
}

/// One name in the document, and its wordings there.
#[uniffi::remote(Record)]
pub struct IdentityRow {
    /// Its number in the Vault. Somebody new, and words that were kept, have
    /// a key of this document instead.
    pub id: String,
    /// Empty for words that were kept.
    pub alias: String,
    pub category: Category,
    /// As they stand in the document: the kept one of a combined name, and
    /// then the fullest first.
    pub originals: Vec<String>,
    /// Proposed and replaced mentions.
    pub mentions: u64,
    pub proposed: u64,
    /// Belongs to…: the person or organization a contact or identifier
    /// belongs to.
    pub owner: Option<String>,
    /// Proposed while any mention is; kept when every mention is kept;
    /// replaced otherwise.
    pub state: MentionState,
    /// What the identity list counts, and All reaches: every mention of it.
    pub mention_count: u64,
}

/// One row of the category menu: choosing `category` gives `alias`, or
/// keeps the alias as it is when `None` (desktop's #179).
#[uniffi::remote(Record)]
pub struct CategoryChoice {
    pub category: Category,
    pub alias: Option<String>,
    /// The mention's name is in this category already.
    pub current: bool,
}

/// An undo step Undo or Redo reaches: the toast names it, and
/// the bar moves to where it acted.
#[uniffi::remote(Record)]
pub struct HistoryStep {
    /// Another one means that the action made a step.
    pub id: u64,
    pub kind: StepKind,
    /// "Replace · Riverside Holdings", "Same as · Maya Bennett".
    pub label: String,
    /// What the label names after the kind: a wording, an alias, a
    /// category, a count; empty for none.
    pub subject: String,
    /// The mention it acted on, in this snapshot's text.
    pub range: Option<TextRange>,
    /// The identity there now.
    pub identity: Option<String>,
}

/// Two identities that look like one subject; linking them is
/// the user's explicit choice.
#[uniffi::remote(Record)]
pub struct LinkHint {
    pub from: String,
    pub into: String,
    /// The fuller identity's primary wording: "Looks like …".
    pub wording: String,
}

/// `wording`, a name that no alias can replace where it stands: the user
/// changes the text there.
#[uniffi::remote(Record)]
pub struct ChangeInText {
    pub wording: String,
    pub cause: InTextCause,
}

#[uniffi::remote(Record)]
pub struct ReviewSnapshot {
    pub title: String,
    /// An import's note as one line: the notice, then the counts. The apps
    /// show it until they show `notice` and `left_out` apart (ROADMAP
    /// Comments item 4).
    pub warning: Option<String>,
    /// An import's notice: a partial import (pages OCR skipped).
    pub notice: Option<String>,
    /// The left-out line: what else the Markdown leaves out, counted
    /// ("2 pictures not imported. 3 comments not shown.").
    pub left_out: Option<String>,
    /// The Markdown source; mention ranges index it.
    pub text: String,
    pub mentions: Vec<Mention>,
    /// In category order (Person, Organization, …), then by first mention.
    pub identities: Vec<IdentityRow>,
    /// Merge hints, without the ones dismissed here or in the Project.
    pub link_hints: Vec<LinkHint>,
    pub proposed: u64,
    /// Of `proposed`, what Replace all takes: the others are decided one by
    /// one.
    pub replaceable: u64,
    pub replaced: u64,
    pub kept: u64,
    pub project_id: Option<String>,
    pub can_undo: bool,
    pub can_redo: bool,
    /// The step Undo reverts; after a redo, the step it made again.
    pub undo_step: Option<HistoryStep>,
    /// The step Redo makes again; after an undo, the step it undid.
    pub redo_step: Option<HistoryStep>,
    /// A scan, or the user, looked through all of it, even if nothing was
    /// found; kept with the document.
    pub scanned: bool,
    pub phase: DocumentPhase,
    /// Words that were kept, which no identity in `identities` has. In order
    /// of first mention.
    pub kept_identities: Vec<IdentityRow>,
    /// Changes when `text` does, and only then: an app keeps what it built
    /// from the text (its Markdown styling) while this stays.
    pub text_revision: u64,
    /// What the last Replace left, for the app to say why. Cleared by the
    /// next step.
    pub refused: Option<ChangeInText>,
}

/// Why no alias can take a known name's place.
#[uniffi::remote(Enum)]
pub enum InTextCause {
    /// Bold, a tag or other formatting starts or ends inside it.
    Formatting,
    /// A link starts or ends inside it.
    Link,
    /// It is a word in a footnote label.
    FootnoteLabel,
    /// A letter or digit comes right after it.
    RunsOn,
    /// Anything else.
    Other,
}

/// Where a save left a document.
#[uniffi::remote(Record)]
pub struct SavedDocument {
    pub id: String,
    /// `None`: Unfiled.
    pub project_id: Option<String>,
    /// The save had to change the text, which its view does not show yet.
    pub changed_text: bool,
}

/// The platform's view of a long job, and of the device conditions a scan
/// depends on. Called on the job's thread.
#[uniffi::export(callback_interface)]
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

/// The platform's [`JobProgress`], as the core asks it.
pub(crate) struct Progress(Box<dyn JobProgress>);

impl Progress {
    pub(crate) fn boxed(progress: Box<dyn JobProgress>) -> Box<dyn mdoc_session::JobProgress> {
        Box::new(Self(progress))
    }
}

impl mdoc_session::JobProgress for Progress {
    fn stage(&self, stage: JobStage) {
        self.0.stage(stage)
    }
    fn advanced(&self, done: u64, total: u64) {
        self.0.advanced(done, total)
    }
    fn remaining(&self, seconds: u64) {
        self.0.remaining(seconds)
    }
    fn thermal(&self) -> Thermal {
        self.0.thermal()
    }
    fn free_memory(&self) -> Option<u64> {
        self.0.free_memory()
    }
}

#[uniffi::export]
impl DocumentSession {
    /// One whose document lives in `vault`.
    #[uniffi::constructor]
    pub fn new(vault: Arc<Vault>) -> Arc<Self> {
        Arc::new(Self(CoreDocumentSession::new(Arc::clone(&vault.0))))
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
        options: ImportOptions,
        progress: Option<Box<dyn JobProgress>>,
    ) -> Result<ReviewSnapshot, CoreError> {
        self.0
            .import_file(path, options, progress.map(Progress::boxed))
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
        self.0.import_text_as(text, title, origin)
    }

    /// `import_file`, with a PDF's OCR keeping its finished pages in
    /// `kept`, a folder of the app's: after a cancel, or mdoc stopping,
    /// importing the same file with the same OCR model again recognizes
    /// only the pages left, and gives the Markdown an uninterrupted run
    /// gives. The kept pages are removed once this session takes the
    /// document, or by `discard_kept_import`.
    pub fn import_file_resuming(
        &self,
        kept: String,
        path: String,
        options: ImportOptions,
        progress: Option<Box<dyn JobProgress>>,
    ) -> Result<ReviewSnapshot, CoreError> {
        self.0
            .import_file_resuming(kept, path, options, progress.map(Progress::boxed))
    }

    /// Photos or camera pages picked together, as one document titled
    /// `title`, a page each in the order given: JPEG, PNG, WebP or GIF,
    /// each wrapped in memory as `import_file` wraps one. OCR keeps its
    /// finished pages in `kept` as `import_file_resuming` does;
    /// `discard_kept_images` removes them for the same images.
    pub fn import_images_resuming(
        &self,
        kept: String,
        images: Vec<String>,
        title: String,
        options: ImportOptions,
        progress: Option<Box<dyn JobProgress>>,
    ) -> Result<ReviewSnapshot, CoreError> {
        self.0
            .import_images_resuming(kept, images, title, options, progress.map(Progress::boxed))
    }

    /// The id the next job (import, open or scan) gets: take it just
    /// before the call, and `cancel_job` stops that job whenever the cancel
    /// comes, before it starts or while it runs (#680).
    pub fn next_job(&self) -> u64 {
        self.0.next_job()
    }

    /// Stop job `job` (`next_job`): the running one now, the next one as
    /// it starts; one that ended, or a later one, is left alone.
    pub fn cancel_job(&self, job: u64) {
        self.0.cancel_job(job)
    }

    pub fn snapshot(&self) -> Result<ReviewSnapshot, CoreError> {
        self.0.snapshot()
    }

    /// Minutes a scan of this document takes on this device, rounded, for
    /// "About N minutes on this phone" before a scan expected to take more
    /// than about a minute. `None` for a shorter scan, or before the
    /// device's timed run.
    pub fn scan_estimate(&self, detector: DetectorPaths) -> Option<u32> {
        self.0.scan_estimate(detector)
    }

    /// Scan for candidates: the GLiNER2 detector and the structured rules.
    /// Without `detector` the rules run alone: only UI tests seed candidates
    /// that way, since below the detector floor the apps offer no Find
    /// names. A detector scan has no fixed deadline: it stops
    /// only after a minute without progress, refuses to start without
    /// enough free memory, reports the time it has left and pauses while
    /// the phone is too hot. The review stays usable meanwhile; a change of
    /// the text discards the scan's result.
    pub fn scan(
        &self,
        detector: Option<DetectorPaths>,
        progress: Option<Box<dyn JobProgress>>,
    ) -> Result<ReviewSnapshot, CoreError> {
        self.0.scan(detector, progress.map(Progress::boxed))
    }

    /// The structured rules alone (an email address, a link, a tax or
    /// insurance number), proposed as a scan's finds are, on a phone that
    /// has not downloaded its name finder (#1153). Unlike `scan` it leaves
    /// the document unscanned: no names were looked for.
    pub fn propose_rules(&self) -> Result<ReviewSnapshot, CoreError> {
        self.0.propose_rules()
    }

    /// Candidates found elsewhere, ingested as a scan's are.
    pub fn add_candidates(&self, candidates: Vec<Candidate>) -> Result<ReviewSnapshot, CoreError> {
        self.0.add_candidates(candidates)
    }

    /// At Done, after `end_typing`, and before Copy for AI or Share: what was
    /// typed since it was scanned is scanned as a fresh document is, by the
    /// name finder with `detector`, or by the rules alone without one, which
    /// on a phone that finds no names leaves them to the user. The text
    /// changing meanwhile leaves it all for the next call.
    pub fn scan_edits(
        &self,
        detector: Option<DetectorPaths>,
        progress: Option<Box<dyn JobProgress>>,
    ) -> Result<ReviewSnapshot, CoreError> {
        self.0.scan_edits(detector, progress.map(Progress::boxed))
    }

    /// Replace `range` (UTF-8 offsets into the text) with `text`, as typed
    /// in edit mode: a new "Typing" step, or part of the last one while the
    /// run of typing goes on. The view then makes `Typed::edits`. The
    /// platform sends committed text only, never marked (IME) text.
    /// `revision`: that of the text it was typed in.
    pub fn type_text(
        &self,
        range: TextRange,
        text: String,
        revision: u64,
    ) -> Result<Typed, CoreError> {
        self.0.type_text(range, text, revision)
    }

    /// Apply one edit-mode command's edits (a toolbar or formatting-keyboard
    /// button, ⌘B, the link sheet: `editor_*`'s answer as the view applied
    /// it) as a "Formatting" undo step of its own. The edits are sorted and
    /// in UTF-8 offsets of the text before any of them, which has `revision`.
    pub fn format_text(&self, edits: Vec<EditorEdit>, revision: u64) -> Result<Typed, CoreError> {
        self.0.format_text(edits, revision)
    }

    /// The next typed edit starts an undo step of its own: the caret moved
    /// away, or edit mode ended.
    pub fn end_typing(&self) {
        self.0.end_typing()
    }

    /// After a typing pause: what the document asks about now. A typed edit
    /// meanwhile leaves it for the next pause.
    pub fn discover(&self) -> Result<ReviewSnapshot, CoreError> {
        self.0.discover()
    }

    /// The document's notes as typed; empty when it has none or no
    /// document is read.
    pub fn notes(&self) -> String {
        self.0.notes()
    }

    /// Replace the notes. Not an undo step; the next save writes them
    /// (`save_pending_into_vault`), as it does a review action.
    pub fn set_notes(&self, notes: String) -> Result<(), CoreError> {
        self.0.set_notes(notes)
    }

    /// The id of the AI Reply this document was promoted from, as its
    /// record says; the reply may have been deleted since
    /// (`Vault::reply_info`).
    pub fn from_reply(&self) -> Option<String> {
        self.0.from_reply()
    }

    /// The title, Project and phase; `None` before a document is read.
    pub fn info(&self) -> Option<SessionInfo> {
        self.0.info()
    }

    /// Hide name's callout for a selection outside any name: what it
    /// hides and the categories Hide as offers. Refused with the reason
    /// (nothing to hide, a cut through a name, Markdown formatting).
    pub fn hide_target(&self, range: TextRange) -> Result<WordsTarget, ReviewError> {
        self.0.hide_target(range)
    }

    /// Fix the words begins on `mention`: the review as it shows while its
    /// words are fixed, where the handles start and how far they reach.
    pub fn fix_words_draft(&self, mention: u64) -> Result<FixWordsDraft, ReviewError> {
        self.0.fix_words_draft(mention)
    }

    /// Fix the words' Hide «…» for `words` of `mention`'s draft: the words
    /// it would take, or why it can't.
    pub fn fix_words_target(
        &self,
        mention: u64,
        words: TextRange,
    ) -> Result<WordsTarget, ReviewError> {
        self.0.fix_words_target(mention, words)
    }

    /// The file family a first save into the Vault records, when the app
    /// knows better than the import: a camera page is `Scan`, where
    /// `import_images_resuming` takes every image as `Image`. A document saved
    /// already keeps the kind it was saved with.
    pub fn set_source_kind(&self, kind: DocumentSourceKind) -> Result<(), CoreError> {
        self.0.set_source_kind(kind)
    }

    /// This phone runs no name finder: the user looks through a document
    /// themselves (`confirm_names_checked`), and only the rules find an email
    /// address or a number, once, before the first save.
    pub fn set_no_name_finder(&self, no_name_finder: bool) {
        self.0.set_no_name_finder(no_name_finder)
    }

    /// Apply `action`; the snapshot after. It is stored when this returns.
    pub fn review(&self, action: ReviewAction) -> Result<ReviewSnapshot, ReviewError> {
        self.0.review(action)
    }

    /// How many places Keep and Not a name on `mention` change in `scope`: of
    /// all of a name only the same words.
    pub fn leaves(&self, mention: u64, scope: Scope) -> Result<u32, ReviewError> {
        self.0.leaves(mention, scope)
    }

    /// The category menu for `mention` in `scope`: every category with the
    /// alias choosing it gives.
    pub fn category_choices(
        &self,
        mention: u64,
        scope: Scope,
    ) -> Result<Vec<CategoryChoice>, ReviewError> {
        self.0.category_choices(mention, scope)
    }

    /// The alias that `ReviewAction::Rename` would give, or why it would
    /// refuse. Nothing changes. A document that has no record yet can't say:
    /// its names get their numbers with it.
    pub fn renamed(
        &self,
        mention: u64,
        scope: Scope,
        label: String,
    ) -> Result<String, ReviewError> {
        self.0.renamed(mention, scope, label)
    }

    /// Copy for AI: the document's text as it leaves now, recorded first, or
    /// why it may not (`ReviewError::NotReady`).
    pub fn hand_off(&self) -> Result<HandOff, ReviewError> {
        self.0.hand_off()
    }

    /// Share: as [`Self::hand_off`].
    pub fn share(&self) -> Result<HandOff, ReviewError> {
        self.0.share()
    }

    /// Why [`Self::hand_off`] would refuse now, as far as the document can
    /// tell; none before it is read, too.
    pub fn not_ready(&self) -> Option<NotReady> {
        self.0.not_ready()
    }

    /// What `range` (UTF-8 offsets in the snapshot's text) holds. A range
    /// cutting into a word is checked as the whole word. Writes nothing.
    pub fn check_selection(&self, range: TextRange) -> Result<SelectionCheck, CoreError> {
        self.0.check_selection(range)
    }

    /// "Replace N and copy": the proposals in `range` or across its edges
    /// replaced as Replace all replaces them, as one "Replace in selection"
    /// undo step (its subject the count). The other proposals stay.
    pub fn replace_selection(&self, range: TextRange) -> Result<SelectionReplaced, ReviewError> {
        self.0.replace_selection(range)
    }

    /// The user copies `text`, which stands at `range`, by hand: what to put on
    /// the clipboard. What it carries is recorded first, so a reply to it reads
    /// its names; where that fails the copy goes all the same. None where the
    /// text there is another by now. Off the main thread.
    pub fn copy_by_hand(&self, range: TextRange, text: String) -> Option<HandCopy> {
        self.0.copy_by_hand(range, text)
    }

    /// Open the Vault document `id` as it was saved, with no rescan, its
    /// names as its Project has them now, and Undo starting here.
    pub fn open_from_vault(&self, id: String) -> Result<ReviewSnapshot, CoreError> {
        self.0.open_from_vault(id)
    }

    /// The Project its first save puts it in; `None`: Unfiled. A document that
    /// has a record is moved instead.
    pub fn join_project(&self, project_id: Option<String>) -> Result<(), CoreError> {
        self.0.join_project(project_id)
    }

    /// Stores what is not stored yet; the first save makes its record.
    pub fn save_into_vault(&self) -> Result<SavedDocument, CoreError> {
        self.0.save_into_vault()
    }

    /// The save that follows typing: `None` where nothing waits, or for a
    /// document that nobody saved yet. From any thread, also while the user
    /// types: what is typed meanwhile waits for the next one. A save that
    /// fails keeps what it was to write for the next.
    pub fn save_pending_into_vault(&self) -> Result<Option<SavedDocument>, CoreError> {
        self.0.save_pending_into_vault()
    }

    /// What other windows and documents did to its names, or to itself, since:
    /// the snapshot after, `None` where nothing changed. The host calls it when
    /// the document comes to the front and after a names-list action.
    pub fn follow_names(&self) -> Result<Option<ReviewSnapshot>, CoreError> {
        self.0.follow_names()
    }

    /// Moves the document as it is into Project `project_id`, or Unfiled for
    /// `None`: its names go with it, and what the user did stays to be undone.
    /// A move back is one more move.
    pub fn move_in_vault(&self, project_id: Option<String>) -> Result<DocumentMove, ReviewError> {
        self.0.move_in_vault(project_id)
    }

    /// [`Self::move_in_vault`] into a new Project named `name`, which keeps
    /// the merge hints dismissed here.
    pub fn move_to_new_project_in_vault(&self, name: String) -> Result<DocumentMove, ReviewError> {
        self.0.move_to_new_project_in_vault(name)
    }

    /// Rename…: its title, trimmed. A new document's stops following its
    /// first line.
    pub fn rename_in_vault(&self, title: String) -> Result<String, CoreError> {
        self.0.rename_in_vault(title)
    }

    /// A new document takes `first_line_title` of its text as its title, until
    /// the user renames it: the title when it changed.
    pub fn follow_first_line_in_vault(&self) -> Result<Option<String>, CoreError> {
        self.0.follow_first_line_in_vault()
    }

    /// A new document left empty, with no notes either, goes, its record too
    /// once saved, unless another window wrote in it. True when it went; the
    /// session then holds no document.
    pub fn discard_if_empty_in_vault(&self) -> Result<bool, CoreError> {
        self.0.discard_if_empty_in_vault()
    }

    /// "I checked the names myself" of `text`: false, with nothing checked,
    /// where the document has another by now, or one the rules can't read.
    pub fn confirm_names_checked(&self, text: String) -> Result<bool, CoreError> {
        self.0.confirm_names_checked(text)
    }
}

#[cfg(not(target_os = "android"))]
#[uniffi::export]
impl DocumentSession {
    /// Hand the import's unlock to the open document. The iOS library can
    /// keep a session after its screen is closed, so the session lets go.
    pub fn take_unlocked_docx(&self) -> Option<Arc<crate::original::UnlockedDocx>> {
        self.0
            .take_unlocked_docx()
            .map(crate::original::UnlockedDocx::new)
    }
}

/// Every occurrence of `wording` in `text` as UTF-8 byte ranges, left to
/// right without overlaps; NFC and NFD spellings match each other
/// (`mdoc_pii::view::occurrences`).
#[uniffi::export]
pub fn occurrences(text: String, wording: String) -> Vec<TextRange> {
    mdoc_session::occurrences(text, wording)
}

/// `image` as the copy a phone keeps for its Original: the same pixels
/// without metadata (EXIF with its GPS position, camera and dates, XMP,
/// profiles, comments), its orientation kept. `None` for a format the core
/// doesn't rewrite (HEIC, TIFF) or a file it can't parse, which the phone's
/// operating system then draws as an upright JPEG without metadata, or the
/// phone refuses.
#[uniffi::export]
pub fn image_without_metadata(image: Vec<u8>) -> Option<Vec<u8>> {
    mdoc_session::image_without_metadata(image)
}

/// The title a new document takes from its text: its first line
/// with words, as the line reads rendered, without a heading's `#`, a
/// quote's `>`, a list's or task's marker or the inline markers (`**`, a
/// link's target), its spaces collapsed, trimmed, and at most 60
/// characters, cut at a word when it can be. Blank lines, fences and rules
/// are passed over; a table row gives its cells. `None` when no line has
/// words.
#[uniffi::export]
pub fn first_line_title(text: String) -> Option<String> {
    mdoc_session::first_line_title(text)
}

/// Remove the OCR pages kept in `kept` for an import of `source` that has
/// not completed (`DocumentSession::import_file_resuming`), when the user
/// drops it. Call it before removing `source`: kept pages are found by the
/// file's digest.
#[uniffi::export]
pub fn discard_kept_import(kept: String, source: String) -> Result<(), CoreError> {
    mdoc_session::discard_kept_import(kept, source)
}

/// `discard_kept_import` for images imported together
/// (`DocumentSession::import_images_resuming`), in the same order.
#[uniffi::export]
pub fn discard_kept_images(kept: String, images: Vec<String>) -> Result<(), CoreError> {
    mdoc_session::discard_kept_images(kept, images)
}
