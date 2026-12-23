//! The bindings of the core's `DocumentSession` (`mdoc_session::document_session`):
//! its records as remote types, and the object the platform holds.
use crate::{
    CoreError, ReviewError,
    setup::{DetectorPaths, OcrPaths},
    text::{EditorEdit, TextRange},
    vault::{DocumentMove, DocumentSourceKind, ProjectInfo, Vault},
};
use mdoc_session::DocumentSession as CoreDocumentSession;
pub use mdoc_session::leaving::InTextCause;
pub use mdoc_session::{
    Candidate, Category, CategoryChoice, DocumentOrigin, DocumentPhase, Doubt, FixWordsDraft,
    HandCopy, HandOff, HistoryStep, IdentityRow, ImportOptions, JobStage, LinkHint, Mention,
    MentionState, ProposedName, ReviewAction, ReviewSnapshot, SavedVaultChange, SavedVaultDocument,
    Scope, SelectionCheck, SelectionReplaced, SessionInfo, StepKind, Thermal, Typed, WordsTarget,
    WrittenOutRemedy,
};
use std::sync::Arc;

/// One open document, from intake to the AI and back: the core's
/// `DocumentSession`.
#[derive(uniffi::Object)]
pub struct DocumentSession(pub(crate) Arc<CoreDocumentSession>);

/// A hand copy as its text was taken: the aliases it carried.
#[uniffi::remote(Object)]
pub struct HandCopy;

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
/// `IdentityRow::id`, their name's id.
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
    /// Not a name: the mark, or every mark of its identity,
    /// comes off with no trace; replaced text returns first.
    NotAName {
        mention: u64,
        scope: Scope,
    },
    /// Every proposal, and applied aliases corrected.
    ReplaceAll,
    /// Selected text as a proposal of every exact repeat, in `category`
    /// unless the wording is proposed already; none: the core's guess.
    Mark {
        range: TextRange,
        category: Option<Category>,
    },
    /// Fix the words: the mention takes `words`, a range of its
    /// draft (`DocumentSession::fix_words_draft`, where a replaced mention
    /// shows its original); the new wording replaces the old one
    /// everywhere it fits, each mention keeping its own name; one whose name
    /// only mdoc told apart goes where a new find of the new wording goes.
    /// One undo step.
    FixWords {
        mention: u64,
        words: TextRange,
    },
    /// Selected text marked, then every mention of it replaced.
    ReplaceSelection {
        range: TextRange,
        category: Category,
    },
    /// An alias another identity has fails with `ReviewError::AliasTaken`;
    /// one another name of its door holds or held, with `AliasHeld`.
    Rename {
        mention: u64,
        scope: Scope,
        alias: String,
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
    /// The answer to `Mention::doubt`: its full name is the known person's
    /// (`same`), or a person's of its own.
    AnswerDoubt {
        mention: u64,
        same: bool,
    },
    SetOwner {
        identity: String,
        owner: Option<String>,
    },
    /// Same as… from a merge hint, or for a whole identity.
    Link {
        from: String,
        into: String,
    },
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

/// What Copy for AI and Share need from the session: its refusal while
/// proposals are pending, and the shared file's name. The text the apps
/// send is the Vault's checked text (`Vault::text_for_ai`), never `text`.
#[uniffi::remote(Record)]
pub struct HandOff {
    /// The alias-only note, then the session's text (`copy_for_ai`),
    /// unchecked against the Project's names: not what leaves.
    pub text: String,
    /// The shared `.md` file's name (`Vault::share_file_name`): a neutral
    /// "Document 3 – 2026-11-25.md", nothing of the title.
    pub file_name: String,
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
    /// Replace, of one mention or of an identity's.
    Replace,
    /// Keep, of one mention or of an identity's.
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
    /// Same as…: an identity, or one mention, linked to another identity.
    SameAs,
    /// A mention split off under an alias of its own.
    NewAlias,
    /// Belongs to…: a contact's owner set or cleared.
    Owner,
    /// A run of typing in edit mode, coalesced as desktop's
    /// editor coalesces it.
    Typing,
    /// One edit-mode command: a toolbar or formatting-keyboard
    /// button, a hardware shortcut or the link sheet.
    Formatting,
    /// Fix the words: a name's span moved, its new wording in
    /// the old one's place everywhere it fits.
    FixWords,
    /// Not a name: marks taken off, of one mention or of an
    /// identity's.
    NotAName,
}

/// What one typed edit did, for the edit view: small, since it comes back
/// on every keystroke (the full snapshot follows the typing pause).
#[uniffi::remote(Record)]
pub struct Typed {
    /// The text's revision after the edit (`ReviewSnapshot::text_revision`).
    pub text_revision: u64,
    /// The text's length in UTF-16 code units: the view compares it with
    /// its own, and sends its whole text again if they differ.
    pub utf16_len: u64,
    /// The edit started a new undo step rather than joining the last one.
    pub new_step: bool,
    /// The edit overlapped an applied alias, which stops tracking it: that
    /// mention won't restore.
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
    /// Scanned and unchanged since, no proposal in it, no name its Project
    /// knows written out: Copy, unmarked.
    Clean,
    /// Scanned, not clean; its copy is marked. With `proposals`, "Replace
    /// N and copy" (N = `proposals`), then "Copy with names"; without,
    /// "Copy with names" alone.
    NotClean {
        /// Pending proposals in it or across its edges.
        proposals: u64,
        /// A paragraph it touches changed since it was scanned.
        changed_since_scan: bool,
        /// Names its Project knows still written out once its proposals
        /// are replaced (a Keep, a name another document added).
        known_names: u64,
    },
    /// The document was never scanned: "Copy with names" alone, marked.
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

/// A mention that may be a known person or someone else ("Bennett" in
/// "Daniel Bennett" beside Maya Bennett): the question the user answers
/// (`ReviewAction::AnswerDoubt`). Until then no action on all of the known
/// person's mentions decides it.
#[uniffi::remote(Record)]
pub struct Doubt {
    /// The other full name it stands in: "Daniel Bennett".
    pub name: String,
    /// The known person's name: "Maya Bennett".
    pub known: String,
    /// Whether Same person gives the whole name the known one's alias. With
    /// no one left to join, it gets an alias of its own, as Different
    /// person does.
    pub joins: bool,
}

/// One mention in the text, in source order.
#[uniffi::remote(Record)]
pub struct Mention {
    /// Byte range in `ReviewSnapshot::text`; transitions name mentions by it.
    pub range: TextRange,
    pub state: MentionState,
    /// The original wording; for a replaced mention, what the alias stands for.
    pub original: String,
    /// The alias it has or would get; none for a kept mention without an identity.
    pub alias: Option<String>,
    pub category: Category,
    /// Its identity's `IdentityRow::id`.
    pub identity: Option<String>,
    /// Stays the same while the mention does, across Replace, Keep, edits
    /// elsewhere, Undo and Redo; transitions by id take it.
    pub id: u64,
    #[uniffi(default = None)]
    /// Its question, while it is proposed and in doubt.
    pub doubt: Option<Doubt>,
}

/// Where a document's review stands, as lists and the review bar show it.
#[uniffi::remote(Enum)]
pub enum DocumentPhase {
    /// Never scanned, nor proposed names some other way.
    Unscanned,
    /// Scanned, with proposals waiting. In a list with none proposed: moved
    /// since its last save, so not Ready until its next save, which Copy for
    /// AI and Share make (#1292); "Moved · open it to share".
    Reviewing,
    /// Scanned, nothing waiting: ready for Copy for AI.
    Ready,
}

/// One identity: an alias and the wordings it stands for.
#[uniffi::remote(Record)]
pub struct IdentityRow {
    /// Its name's id. An identity whose name could not be written has a key
    /// of this session instead, which the Vault takes for no name.
    pub id: String,
    pub alias: String,
    pub category: Category,
    /// The primary wording first, the one restore puts back.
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
    /// What the identity list counts, and All reaches: every mention of it
    /// in the text (kept ones included) but those in doubt.
    pub mention_count: u64,
    #[uniffi(default = 0)]
    /// Its proposed mentions in doubt (`Mention::doubt`).
    pub doubts: u64,
    #[uniffi(default = true)]
    /// Whether another name may be joined to it: not while only questions
    /// are left of it. Same as and a merge into it are refused then.
    pub joinable: bool,
}

/// One row of the category menu: choosing `category` gives `alias`, or
/// keeps the alias as it is when `None` (desktop's #179).
#[uniffi::remote(Record)]
pub struct CategoryChoice {
    pub category: Category,
    pub alias: Option<String>,
    /// The mention's identity is in this category already.
    pub current: bool,
}

/// An undo step Undo or Redo reaches: the toast names it, and
/// the bar moves to where it acted.
#[uniffi::remote(Record)]
pub struct HistoryStep {
    pub kind: StepKind,
    /// "Replace · Riverside Holdings", "Same as · Maya Bennett".
    pub label: String,
    /// What the label names after the kind: a wording, an alias, a
    /// category, a count; empty for none.
    pub subject: String,
    /// The mention it acted on, in this snapshot's text: for the step Undo
    /// reverts, where it is now; for the one Redo makes, where it is before.
    pub range: Option<TextRange>,
    /// The identity it acted on, in this snapshot.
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
    pub replaced: u64,
    pub kept: u64,
    pub project_id: Option<String>,
    pub can_undo: bool,
    pub can_redo: bool,
    /// The step Undo reverts; after a redo, the step it made again.
    pub undo_step: Option<HistoryStep>,
    /// The step Redo makes again; after an undo, the step it undid.
    pub redo_step: Option<HistoryStep>,
    /// Scanned, or names proposed some other way, even if none were found;
    /// kept with the document.
    pub scanned: bool,
    /// An edit changed paragraphs not scanned since: the document is not
    /// Ready, even with nothing proposed, until `DocumentSession::scan_edits`.
    pub edits_unscanned: bool,
    pub phase: DocumentPhase,
    /// Names kept everywhere: no identity in `identities` any more, but
    /// their kept mentions still name them, so the list shows them as kept.
    /// In order of first mention.
    pub kept_identities: Vec<IdentityRow>,
    /// Changes when `text` does, and only then: an app keeps what it built
    /// from the text (its Markdown styling) while this stays.
    pub text_revision: u64,
    /// What the last step refused, for the app to say: words Replace left,
    /// because an alias there would run on into the text after them; or an
    /// Undo or Redo of a name another document changed since, where the
    /// text shows the names as they are now (#1645). Cleared by the next
    /// step.
    pub refused: Option<String>,
}

/// Where `save_into_vault` put the document.
/// What lets a document leave that its review shows nothing to act on
/// for ([`DocumentSession::written_out_remedy`]).
#[uniffi::remote(Enum)]
pub enum WrittenOutRemedy {
    /// `wording`, a name its Project knows, leaves with only `alias`
    /// replaced inside it: Fix the words of `alias` to cover it.
    FixWords { wording: String, alias: String },
    /// Close and reopen the document to review it.
    Reopen,
    /// `alias` spells a name the Vault knows: rename it.
    OtherAlias { alias: String },
    /// `wording`, a known name, stands where no alias can take its place:
    /// change the text, as `cause` says.
    EditText { wording: String, cause: InTextCause },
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

#[uniffi::remote(Record)]
pub struct SavedVaultDocument {
    /// Its id in the Vault.
    pub id: String,
    /// The Project it is in; `None`: Unfiled.
    pub project: Option<ProjectInfo>,
    /// The review after saving.
    pub review: ReviewSnapshot,
}

/// What `save_pending_into_vault` saved.
#[uniffi::remote(Record)]
pub struct SavedVaultChange {
    pub id: String,
    /// `None`: Unfiled.
    pub project_id: Option<String>,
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
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self(CoreDocumentSession::new()))
    }

    /// One whose document is to be saved in `vault`: the names it makes
    /// before that take the Vault's numbers, so filing it renumbers none.
    #[uniffi::constructor]
    pub fn in_vault(vault: Arc<Vault>) -> Arc<Self> {
        Arc::new(Self(CoreDocumentSession::in_vault(Arc::clone(&vault.0))))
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

    /// Pasted or shared text, taken as Markdown.
    pub fn import_text(&self, text: String, title: String) -> Result<ReviewSnapshot, CoreError> {
        self.0.import_text(text, title)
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

    /// Stop the running import or scan; it fails with `CoreError::Cancelled`
    /// at its next checkpoint (model loads and native calls finish first).
    /// With no job running it does nothing, so a cancel that comes late
    /// never stops a later job; to stop a job that may not have started
    /// yet, use `cancel_job(next_job())`.
    pub fn cancel(&self) {
        self.0.cancel()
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
    /// the phone is too hot. The
    /// review stays usable meanwhile; a transition that changes the text
    /// (Replace, Keep of a replaced mention) or a new import discards the
    /// scan's result, as an edit does on desktop.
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
    /// the document unscanned: no names were looked for, so Find names is
    /// still offered, and a save with no proposals left records it Ready
    /// only where `set_no_name_finder` says this phone finds none.
    pub fn propose_rules(&self) -> Result<ReviewSnapshot, CoreError> {
        self.0.propose_rules()
    }

    /// Candidates found elsewhere, ingested as a scan's are.
    pub fn add_candidates(&self, candidates: Vec<Candidate>) -> Result<ReviewSnapshot, CoreError> {
        self.0.add_candidates(candidates)
    }

    /// Replace the mention at `range` (a snapshot's mention range), or every
    /// mention of its identity.
    pub fn replace(&self, range: TextRange, scope: Scope) -> Result<ReviewSnapshot, CoreError> {
        self.0.replace(range, scope)
    }

    /// Replace every proposal.
    pub fn replace_all(&self) -> Result<ReviewSnapshot, CoreError> {
        self.0.replace_all()
    }

    /// Keep the original at `range`, or every mention of its identity.
    pub fn keep(&self, range: TextRange, scope: Scope) -> Result<ReviewSnapshot, CoreError> {
        self.0.keep(range, scope)
    }

    /// Add selected text as a proposal of every exact repeat, in `category`
    /// unless the wording is proposed already.
    pub fn add_selection(
        &self,
        range: TextRange,
        category: Option<Category>,
    ) -> Result<ReviewSnapshot, CoreError> {
        self.0.add_selection(range, category)
    }

    /// Link identity `from` into identity `into`, which keeps its alias:
    /// Same as… from a merge hint, or for a whole identity. One undo step.
    pub fn link(&self, from: String, into: String) -> Result<ReviewSnapshot, CoreError> {
        self.0.link(from, into)
    }

    /// Undo the last step: a decision, a mark or an identity
    /// change. The snapshot's `redo_step` names what it undid and where.
    /// Nothing to undo leaves the review as it is.
    pub fn undo(&self) -> Result<ReviewSnapshot, CoreError> {
        self.0.undo()
    }

    /// Redo the last undone step; the snapshot's `undo_step` names it.
    pub fn redo(&self) -> Result<ReviewSnapshot, CoreError> {
        self.0.redo()
    }

    /// Rename…: the alias of the mention at `range`, or of its identity.
    /// This one splits the mention off under the new alias. An alias another
    /// identity has is refused (`identity_with_alias` names it: Same as is
    /// the way to it), as are retired and malformed ones.
    pub fn rename(
        &self,
        range: TextRange,
        scope: Scope,
        alias: String,
    ) -> Result<ReviewSnapshot, CoreError> {
        self.0.rename(range, scope, alias)
    }

    /// The identity already called `alias`, if any: Rename shows "PERSON_2
    /// is Maya Bennett" with Same as instead of an error.
    pub fn identity_with_alias(&self, alias: String) -> Result<Option<String>, CoreError> {
        self.0.identity_with_alias(alias)
    }

    /// The category menu for the mention at `range` in `scope`: every
    /// category with the alias choosing it gives.
    pub fn category_choices(
        &self,
        range: TextRange,
        scope: Scope,
    ) -> Result<Vec<CategoryChoice>, CoreError> {
        self.0.category_choices(range, scope)
    }

    /// Change the category of the mention at `range`, or of its identity;
    /// This one splits the mention off in the new category.
    pub fn set_category(
        &self,
        range: TextRange,
        scope: Scope,
        category: Category,
    ) -> Result<ReviewSnapshot, CoreError> {
        self.0.set_category(range, scope, category)
    }

    /// Same as…: All links the identity of the mention at `range` into
    /// `target`, which keeps its alias and restore wording; This one moves
    /// only this mention to `target`. Nothing is replaced by it.
    pub fn same_as(
        &self,
        range: TextRange,
        scope: Scope,
        target: String,
    ) -> Result<ReviewSnapshot, CoreError> {
        self.0.same_as(range, scope, target)
    }

    /// New alias: the mention at `range` split off as an identity of its own.
    pub fn new_alias(&self, range: TextRange) -> Result<ReviewSnapshot, CoreError> {
        self.0.new_alias(range)
    }

    /// Belongs to…: `owner`, a person or organization, owns contact or
    /// identifier `identity`; `None` clears it.
    pub fn set_owner(
        &self,
        identity: String,
        owner: Option<String>,
    ) -> Result<ReviewSnapshot, CoreError> {
        self.0.set_owner(identity, owner)
    }

    /// × on a merge hint: hidden from now on, and in the document's Project
    /// once it saves. Not an undo step.
    pub fn dismiss_hint(&self, from: String, into: String) -> Result<ReviewSnapshot, CoreError> {
        self.0.dismiss_hint(from, into)
    }

    /// The alias-only note, then the session's text, byte for byte what
    /// desktop Copy for AI would copy once checked (the parity tests).
    /// Unchecked against the Project's names, so never what leaves: the
    /// apps' Copy for AI and Share send `Vault::text_for_ai`.
    pub fn copy_for_ai(&self) -> Result<String, CoreError> {
        self.0.copy_for_ai()
    }

    /// The same text as [`Self::copy_for_ai`], unchecked: not what Share
    /// sends, which is `Vault::text_for_ai`.
    pub fn share_text(&self) -> Result<String, CoreError> {
        self.0.share_text()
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

#[uniffi::export]
impl DocumentSession {
    /// Apply `action`; the snapshot after. The change waits for
    /// `save_pending_into_vault`, which saves every action since the last
    /// save at once (the save follows the tap).
    pub fn review(&self, action: ReviewAction) -> Result<ReviewSnapshot, ReviewError> {
        self.0.review(action)
    }

    /// Copy for AI and Share: refused while proposals are pending, and
    /// until the document is saved into `vault`, which names the file
    /// (`Vault::share_file_name`). The apps then send `Vault::text_for_ai`,
    /// not `HandOff::text`.
    pub fn hand_off(&self, vault: Arc<Vault>) -> Result<HandOff, ReviewError> {
        self.0.hand_off(Arc::clone(&vault.0))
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

    /// The title, Project and phase; `None` before a document is read.
    pub fn info(&self) -> Option<SessionInfo> {
        self.0.info()
    }
}

#[uniffi::export]
impl DocumentSession {
    /// Replace `range` (UTF-8 offsets into the text) with `text`, as typed
    /// in edit mode: a new "Typing" step, or part of the last one while the
    /// run of typing goes on. The platform sends committed text only, never
    /// marked (IME) text.
    pub fn type_text(&self, range: TextRange, text: String) -> Result<Typed, CoreError> {
        self.0.type_text(range, text)
    }

    /// Apply one edit-mode command's edits (a toolbar or formatting-keyboard
    /// button, ⌘B, the link sheet: `editor_*`'s answer as the view applied
    /// it) as a "Formatting" undo step of its own. The edits are sorted and
    /// in UTF-8 offsets of the text before any of them.
    pub fn format_text(&self, edits: Vec<EditorEdit>) -> Result<Typed, CoreError> {
        self.0.format_text(edits)
    }

    /// The next typed edit starts an undo step of its own: the caret moved
    /// away, or edit mode ended.
    pub fn end_typing(&self) {
        self.0.end_typing()
    }

    /// After a typing pause: discovery finds more mentions of the names
    /// under review in what was typed, as desktop's background discovery
    /// does, without holding the document while it runs. The snapshot
    /// after, which a typed edit meanwhile leaves for the next pause.
    pub fn discover(&self) -> Result<ReviewSnapshot, CoreError> {
        self.0.discover()
    }

    /// At Done, after `end_typing`, and before Copy for AI or Share if the
    /// snapshot's `edits_unscanned` says so: discovery, then the paragraphs
    /// edits changed since they were scanned, scanned as a fresh document
    /// is: by the name finder with `detector` (its memory check and pause
    /// for heat as `scan`'s), or by the rules alone without one, below the
    /// floor. A new name becomes a proposal, so the document is Ready again
    /// only once it is decided; an edit with no new name is Ready again with
    /// no click. Nothing owed returns the snapshot as it is. The text
    /// changing meanwhile leaves the paragraphs owed, for the next call.
    pub fn scan_edits(
        &self,
        detector: Option<DetectorPaths>,
        progress: Option<Box<dyn JobProgress>>,
    ) -> Result<ReviewSnapshot, CoreError> {
        self.0.scan_edits(detector, progress.map(Progress::boxed))
    }
}

#[uniffi::export]
impl DocumentSession {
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
}

#[uniffi::export]
impl DocumentSession {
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
}

#[uniffi::export]
impl DocumentSession {
    /// What `range` (UTF-8 offsets in the snapshot's text) holds. Clean
    /// when the document was scanned (below the floor, names decided by
    /// hand and checked by the user count, as for Ready) and the
    /// paragraphs the range touches have
    /// not changed since, no proposal is in it or across its edges, and no
    /// name its Project knows is written out in it: the names
    /// `Vault::readiness` checks, read now, with this review's own. A range
    /// cutting into a word is checked as the whole word. Excluded from AI
    /// does not matter here. Writes nothing. The Vault is read without the
    /// document's lock; a document opened or moved meanwhile is read again.
    pub fn check_selection(
        &self,
        vault: Arc<Vault>,
        range: TextRange,
    ) -> Result<SelectionCheck, CoreError> {
        self.0.check_selection(Arc::clone(&vault.0), range)
    }

    /// "Replace N and copy": the proposals in `range` or across its edges
    /// replaced as Replace all replaces them, with the aliases there whose
    /// identity was renamed since, as one "Replace in selection" undo step
    /// (its subject the count). The other proposals stay.
    pub fn replace_selection(&self, range: TextRange) -> Result<SelectionReplaced, CoreError> {
        self.0.replace_selection(range)
    }
}

#[uniffi::export]
impl DocumentSession {
    /// Open the Vault document `id`: its review as it was saved, with no
    /// rescan, its names lined up with its Project's as they are now (a
    /// name another document renamed takes its new alias, one it added is
    /// proposed), and Undo starting afresh. A document with no saved
    /// review (its first write is still to come) opens with its Project's
    /// names proposed.
    pub fn open_from_vault(
        &self,
        vault: Arc<Vault>,
        id: String,
    ) -> Result<ReviewSnapshot, CoreError> {
        self.0.open_from_vault(Arc::clone(&vault.0), id)
    }

    /// Start this document, not yet saved, in Project `project_id`, as
    /// intake from a Project page does: its names take the Project's
    /// aliases and the Project's names are proposed. A document saved
    /// already moves instead (`Vault::move_document`).
    pub fn join_project(
        &self,
        vault: Arc<Vault>,
        project_id: String,
    ) -> Result<ReviewSnapshot, CoreError> {
        self.0.join_project(Arc::clone(&vault.0), project_id)
    }

    /// Save into the Vault: Unfiled intake on a first save, unless it
    /// joined a Project (`join_project`), and its text, review and counts
    /// every time, with its names in its Project or, Unfiled, in its own
    /// mapping. The document first joins its Project as stored now, so
    /// names another document added meanwhile keep their aliases and this
    /// one's move to free numbers.
    pub fn save_into_vault(&self, vault: Arc<Vault>) -> Result<SavedVaultDocument, CoreError> {
        self.0.save_into_vault(Arc::clone(&vault.0))
    }

    /// Its names as its owner's table holds them now (#1696): a rename,
    /// merge or Forget made through another handle, window or document
    /// shows in its text, its edits and Undo kept; a Forget
    /// writes no wording back. The host calls it when the document comes to
    /// the front and after a names-list action, and shows the snapshot.
    /// It reads the table through the door the session acts through,
    /// whichever handle that is. `None`: the table has not changed since.
    pub fn follow_names(&self) -> Result<Option<ReviewSnapshot>, CoreError> {
        self.0.follow_names()
    }

    /// Save what changed since the last save, as `save_into_vault` does;
    /// none when nothing did, no document is read, or the document neither
    /// joined a Project nor had a first save tried (`save_into_vault`). One
    /// with either has a first save owed, made here (#2040): into the
    /// record a failed one made, if it got that far, never a second one.
    /// Several review actions before it make one save. Safe to call from
    /// any thread while review actions go on: an action during the save is
    /// not in it and stays unsaved. A save that fails keeps the change
    /// unsaved, for the next call. A document replaced by an import or open
    /// during the save is not recorded as saved: save before replacing it.
    pub fn save_pending_into_vault(
        &self,
        vault: Arc<Vault>,
    ) -> Result<Option<SavedVaultChange>, ReviewError> {
        self.0.save_pending_into_vault(Arc::clone(&vault.0))
    }

    /// Rename…: this document's title, in its record too once saved into
    /// the Vault. A new document becomes an ordinary one: its title stops
    /// following its first line. The title as kept: trimmed.
    pub fn rename_in_vault(&self, vault: Arc<Vault>, title: String) -> Result<String, CoreError> {
        self.0.rename_in_vault(Arc::clone(&vault.0), title)
    }

    /// Move to New Project, through the Vault: the document saved here
    /// goes into a new Project named `name`, which keeps the merge hints
    /// dismissed here or in its Project between the names that come with
    /// it, not its Project's others. An Unfiled document's are only in this
    /// review until then.
    /// Save first: the host opens the moved document again.
    pub fn move_to_new_project_in_vault(
        &self,
        vault: Arc<Vault>,
        name: String,
    ) -> Result<DocumentMove, CoreError> {
        self.0
            .move_to_new_project_in_vault(Arc::clone(&vault.0), name)
    }

    /// `follow_first_line` for a document in the Vault, or to be saved
    /// there: a new document takes `first_line_title` of its text as its
    /// title when that changed since it last followed, and stays a new
    /// document. `None` when nothing changed.
    pub fn follow_first_line_in_vault(
        &self,
        vault: Arc<Vault>,
    ) -> Result<Option<String>, CoreError> {
        self.0.follow_first_line_in_vault(Arc::clone(&vault.0))
    }

    /// `discard_if_empty` for a document in the Vault, or to be saved
    /// there: a new document left empty, with no notes either, goes, its
    /// record too once saved. True when it went; the session then holds no
    /// document.
    pub fn discard_if_empty_in_vault(&self, vault: Arc<Vault>) -> Result<bool, CoreError> {
        self.0.discard_if_empty_in_vault(Arc::clone(&vault.0))
    }

    /// The file family a first save into the Vault records, when the app
    /// knows better than the import: a camera page is `Scan`, where
    /// `import_images_resuming` takes every image as `Image`. A document saved
    /// already keeps the kind it was saved with.
    pub fn set_source_kind(&self, kind: DocumentSourceKind) -> Result<(), CoreError> {
        self.0.set_source_kind(kind)
    }

    /// This phone is below the name finder's floor: no name finder fits
    /// it (#1091 Q4: the maintainer's (b)). Then a Vault save with no
    /// proposals left records the document Ready, its names decided by
    /// hand, once the user checked them (`confirm_names_checked`, item
    /// 48), so Copy for AI and Share (`Vault::text_for_ai`) take it. It
    /// stays unscanned, so lists keep their labels and a scan is still
    /// offered where one becomes possible. Its first save, and the first
    /// after an open owing a scan, run the rule pack first, so emails,
    /// phone numbers and document numbers are proposed before the
    /// question.
    pub fn set_no_name_finder(&self, no_name_finder: bool) {
        self.0.set_no_name_finder(no_name_finder)
    }

    /// "I checked the names myself" (item 48): below the floor, the user
    /// says so of `text`, the text the question was asked of, and the next
    /// Vault save records it, Ready once no proposals are left. False, with
    /// nothing checked, when the document's text is no longer `text` (a
    /// move or a join changed it meanwhile): ask again. Any change to the
    /// text takes the check back, so the next Copy for AI asks again;
    /// unchanged text never does, reopened too. Above the floor it changes
    /// nothing: a scan decides there.
    pub fn confirm_names_checked(&self, text: String) -> Result<bool, CoreError> {
        self.0.confirm_names_checked(text)
    }

    /// Whether the user checked the names of the text as it is now
    /// (`confirm_names_checked`); false with no document.
    pub fn names_checked(&self) -> bool {
        self.0.names_checked()
    }

    /// Refused as `Readiness::NamesNotReplaced` while its review shows no
    /// proposal and no Keep, the step that lets it leave (#1961): Fix the
    /// words of the alias that covers a known wording only in part; else,
    /// for a whole known wording written out, reopening it, which proposes
    /// that wording; else another alias for the one that spells a known
    /// wording. `None` for any other state, for a known wording around a
    /// word its Not a name or Keep excuses, and for a lone word of a known
    /// name: no step proposes those (#2017).
    pub fn written_out_remedy(&self, vault: Arc<Vault>) -> Option<WrittenOutRemedy> {
        self.0.written_out_remedy(Arc::clone(&vault.0))
    }

    /// `text` leaves the document as it is, a copy by hand (#1955 decision
    /// 7): never refused. Reads the aliases it carries now: call it as the
    /// text is taken, before anything can change the document. It keeps and
    /// writes nothing: once the copy is made, [`Self::write_copy`] does.
    pub fn read_copy(
        &self,
        vault: Arc<Vault>,
        text: String,
    ) -> Result<Option<Arc<HandCopy>>, CoreError> {
        self.0.read_copy(Arc::clone(&vault.0), text)
    }

    /// The copy [`Self::read_copy`] read was made: records what it carried,
    /// whatever changed since; one read before the first save waits for that
    /// save, unless it was made meanwhile. Off the main thread.
    pub fn write_copy(&self, vault: Arc<Vault>, copy: Arc<HandCopy>) -> Result<(), CoreError> {
        self.0.write_copy(Arc::clone(&vault.0), copy)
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
