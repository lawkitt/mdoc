import Foundation
import MdocFFI
import Observation
import PDFKit
import SwiftUI
import UIKit

/// One document screen. It holds the core's latest snapshot and view state
/// only; every change goes through the session and comes back as a new
/// snapshot.
@MainActor
@Observable
final class DocumentViewModel {
    enum Pane: Hashable {
        case text, original, reply
    }

    /// The header's one primary action, following the document's state.
    enum PrimaryAction: Equatable {
        case recognize(resume: Bool)
        /// An import of a file that needs no recognition stopped before
        /// its text was read (ADR 0088).
        case finishImport
        case findNames
        case running(JobKind, JobUpdate?)
        /// Another document's job holds the one slot.
        case waiting
        case replaceAll(Int)
        /// Replace all takes none of the names left, so many: each is
        /// decided on its own.
        case review(Int)
        case handOff
    }

    let session: any DocumentSession
    /// The device runs the name detector. Below the floor the document
    /// offers no Find names and says why (ADR 0088); a phone timed past the
    /// speed ceiling drops below it while documents are open (ADR 0120).
    var findsNames: Bool { canFindNames() }
    private let canFindNames: @MainActor () -> Bool
    private let jobs: LongJobRunner
    private let storage: MdocStorage
    /// The lists show what changed: a title, a phase.
    let onChange: () -> Void

    private(set) var snapshot: DocumentSnapshot { didSet { leaving = [:] } }
    /// The answers of `fewer`, by the mention or the name asked about: rows
    /// draw them again and again.
    @ObservationIgnored var leaving: [AnyHashable: Int?] = [:]
    /// The review bar: the name under review, its scope, the focus, the
    /// pulled-up view, the hint line and the pending reveal (ADR 0104: one
    /// value with one way to change it). Views read it and send intents.
    private(set) var review: ReviewState
    /// "Same as Maya Bennett · Undo" and the like.
    var toast: ToastMessage?
    /// The window's undo manager while this document shows in it
    /// (ADR 0098's system undo); `attachSystemUndo` sets it.
    weak var systemUndo: UndoManager?
    /// This document's steps on the window's undo stack, put back when it
    /// shows again: the window holds the shown document's steps only (#672).
    var systemUndoSteps = 0
    /// The screen the window's steps belong to (`attachSystemUndo`).
    var systemUndoScreen: UUID?
    var showsFind = false
    /// The import's notice card was closed, for as long as this model
    /// lives: the note itself is never kept on reopen.
    var noticeClosed = false
    /// The rendered original's comments once the Original has shown: the
    /// title menu's Show comments and "Not on the page (N)".
    var originalComments: DocxComments?
    private enum OriginalUnlock {
        case pdf(PDFDocument)
        case docx(UnlockedDocx)
    }

    /// The unlocked Original lives in memory until the document closes.
    private var originalUnlock: OriginalUnlock?
    @ObservationIgnored private var originalUnlockGeneration = 0

    var unlockedOriginal: PDFDocument? {
        if case .pdf(let document) = originalUnlock { document } else { nil }
    }

    var unlockedDocx: UnlockedDocx? {
        if case .docx(let source) = originalUnlock { source } else { nil }
    }

    /// The comment sheet, at a thread of the original's comments; nil
    /// while closed.
    var commentSheet: CommentSheetState?
    /// Adjust Words in progress (ADR 0114, 0115); nil otherwise. Changed
    /// only by the `+Words` intents, and ended by any other change, which
    /// also puts the one-time demo away until next time.
    var wordsFix: WordsFix? {
        didSet { if wordsFix == nil { endAdjustWordsDemo(learned: false) } }
    }
    /// Adjust Words' one-time demo shows: a ghost handle in the text and a
    /// caption over the bar (`ReviewHint.adjustWords`).
    var adjustWordsDemo = false
    /// Edit mode (ADR 0109): the keyboard is up on the text, candidates are
    /// dimmed and not tappable, the review bar is hidden. Changed only by
    /// `enterEditMode` and `doneEditing`.
    var isEditing = false
    /// Typing's state between snapshots. Not observed: a keystroke never
    /// draws the screen again.
    @ObservationIgnored var typing = TypingState()
    /// Done's work off the main thread (discovery, the edit scan, the
    /// save), the last Done's, which waits for the one before; and how many
    /// Dones have work left. Find names waits for it, and the model stays
    /// while it runs (#1255).
    @ObservationIgnored var doneWork: Task<Void, Never>?
    @ObservationIgnored var donesLeft = 0
    /// Bumped to show the system find bar over the text (ADR 0109).
    var findBarRequest = 0
    /// Edit mode's link sheet (ADR 0109): the Link key, ⌘K or the link
    /// chip's Edit.
    var linkDraft: LinkDraft?
    /// Try a sample's names, proposed once recognition has read the text.
    var storedNames: [SampleDocument.Name]?
    /// Identities wanted: a regular window shows them in the inspector or
    /// the right column. The user's intent, apart from how it shows
    /// (ADR 0104).
    private(set) var wantsIdentities = false
    /// The right-edge drawer of a compact window is open. Only opening
    /// Identities there opens it: a window that narrows never does (#674).
    private(set) var identitiesDrawerOpen = false
    /// Identities showed in a regular window when edit mode began: they
    /// come back on Done (ADR 0110).
    private var identitiesBeforeEditing = false
    /// The window this document shows in, which `windowChanged` sets.
    private(set) var layout: DocumentLayout = .compact
    /// Where Identities showed when the last change settled; nil before the
    /// document first showed in a regular window.
    private var settledPlacement: IdentitiesPlacement?
    private(set) var pane: Pane = .text
    /// Type a reply: the sheet for a reply written by hand.
    var showsReplySheet = false
    /// Notes: the sheet with the document's private notes.
    var showsNotes = false
    var share: ShareItems?
    /// Ask AI's share sheet, apart from Share's: its end starts the wait
    /// for the AI app's answer (`+AskAI`).
    var askAIShare: ShareItems?
    /// Where Ask AI's wait for the answer stands; nil when nothing waits.
    /// Changed only by the `+AskAI` intents.
    var replyOffer: ReplyOffer?
    /// mdoc went to the background since Ask AI's sheet opened: the user
    /// has been in another app.
    @ObservationIgnored var leftSinceAsk = false
    var errorMessage: String?
    /// Keep or Not a name in the list, waiting for the user's word.
    var showing: ShowsOthers?
    /// Copy for AI or Share refused on a tap: why, and the step that
    /// resolves it (#1209).
    var refusal: HandOffRefusal?
    /// The exit that asked "I checked the names myself": it goes on once
    /// the user says so (item 48).
    @ObservationIgnored var askingExit: (@MainActor () -> Void)?
    /// What the Vault says of the document as last saved, checked after
    /// each save (`checkSaved`); nil until then, and again once the text or
    /// its review changes, until the next save.
    var savedRefusal: HandOffRefusal?
    /// The latest `checkSaved`, so an older one never overwrites it.
    @ObservationIgnored var savedCheck: Task<Void, Never>?
    /// A short confirmation such as "Copied for AI".
    private(set) var notice: String?
    /// The notice's symbol: a check, or an hourglass while review waits.
    private(set) var noticeSymbol = "checkmark.circle.fill"
    /// Below the floor, where Find names would be: the device cannot find
    /// names, and selecting text marks one (ADR 0088).
    var showsBelowFloorNote: Bool { !findsNames && snapshot.phase == .unscanned }
    /// The rules marked this document after Not now on the name finder's
    /// download (#1153).
    private(set) var proposedRules = false
    /// Above Find names, once the rules alone marked the document and while
    /// the name finder is still to download: names need it (#1153).
    var showsRulesOnlyNote: Bool { proposedRules && findsNames && primaryAction == .findNames }
    /// Minutes a scan takes on this phone, under Find names when it is
    /// expected to take more than about a minute (ADR 0120).
    var scanEstimate: Int? {
        guard findsNames, primaryAction == .findNames else { return nil }
        // Asked again while there is none: the phone may be timed meanwhile.
        if let kept = estimate, kept.text == snapshot.textRevision, kept.minutes != nil {
            return kept.minutes
        }
        let minutes = session.scanEstimate()
        estimate = (snapshot.textRevision, minutes)
        return minutes
    }
    /// The estimate for the text it was made for, so a long document's text
    /// is not counted on every render.
    @ObservationIgnored private var estimate: (text: UInt64?, minutes: Int?)?

    /// An import that stopped before its text was read, of a file that is
    /// not a scan or photo: the document says "Import not finished". A PDF
    /// counts even when recognition began on it, since the core starts it
    /// for every PDF once the model is in; Finish import keeps its pages.
    var importNotFinished: Bool {
        snapshot.phase == nil && !snapshot.kind.needsRecognition && runningJob == nil
    }

    /// A locked DOCX or PDF waits for its password in the visible pane.
    private(set) var passwordPrompt: PasswordPrompt?

    enum PasswordPrompt: Equatable, Sendable {
        case needed
        /// The last password didn't unlock it.
        case wrong
    }

    /// Recognition or the scan needs a model the device has not downloaded.
    var needsSetup: Bool { waitingForSetup != nil }
    /// The job that asked for setup, run again once the models are in.
    private(set) var waitingForSetup: JobKind?
    /// The model the waiting job needs: recognition needs text recognition,
    /// Find names the name detector (ADR 0090).
    var setupNeeds: ModelPurpose? {
        switch waitingForSetup {
        case .recognize: .ocr
        case .scan: .detector
        case .install, nil: nil
        }
    }

    init(
        session: any DocumentSession, jobs: LongJobRunner, storage: MdocStorage, findsNames: Bool = true,
        canFindNames: (@MainActor () -> Bool)? = nil, onChange: @escaping () -> Void = {}
    ) {
        self.session = session
        self.canFindNames = canFindNames ?? { findsNames }
        self.jobs = jobs
        self.storage = storage
        self.onChange = onChange
        let snapshot = session.snapshot()
        self.snapshot = snapshot
        review = ReviewState(snapshot)
    }

    var id: DocumentID { snapshot.id }

    var hasOriginal: Bool { snapshot.original != .none }

    var runningJob: RunningJob? {
        guard let job = jobs.current, job.documentID == id else { return nil }
        return job
    }

    /// A job of this document stopped when mdoc left the screen.
    var interruption: InterruptedJob? {
        guard let job = jobs.interrupted, job.documentID == id else { return nil }
        return job
    }

    var primaryAction: PrimaryAction {
        if let job = runningJob {
            return .running(job.kind, job.progress)
        }
        switch snapshot.phase {
        case .unscanned where !findsNames:
            // Nothing to find here: marking by selection, then the hand-off.
            // A Project's names can still come in as proposals on import.
            return snapshot.pendingCount > 0 ? decideAll : .handOff
        case nil where jobs.current != nil, .unscanned where jobs.current != nil:
            return .waiting
        case nil where importNotFinished:
            return .finishImport
        case nil:
            return .recognize(resume: snapshot.resumesOCR)
        case .unscanned:
            return .findNames
        case .reviewing:
            return decideAll
        case .ready:
            return .handOff
        }
    }

    private var decideAll: PrimaryAction {
        let left = snapshot.replaceableCount
        return left == 0 && snapshot.pendingCount > 0 ? .review(identityCounts.toReview) : .replaceAll(left)
    }

    // MARK: Jobs

    /// The system's task UI shows a job's title outside the app, so it
    /// never names the document: titles hold client names.
    static let recognizeTaskTitle = String(localized: "Recognizing a document")
    static let findNamesTaskTitle = String(localized: "Finding names")

    func recognize() async {
        await recognize(password: nil)
    }

    /// Unlock on the password card: the import runs again with `password`,
    /// which goes no further than this one call and, for a PDF, the
    /// unlocking of its Original.
    func unlock(password: String) async {
        guard !password.isEmpty else { return }
        await recognize(password: password)
    }

    /// The Original's card: unlocks the locked PDF it shows (`original`,
    /// the snapshot's unless a job just gave a newer one), in memory. False
    /// when `password` doesn't open it.
    @discardableResult
    func unlockOriginal(password: String, in original: OriginalSource? = nil) -> Bool {
        guard case .pdf(let bytes) = original ?? snapshot.original,
              let data = try? bytes.data(),
              let document = PDFDocument(data: data),
              document.isLocked, document.unlock(withPassword: password)
        else { return false }
        originalUnlock = .pdf(document)
        return true
    }

    /// The Original asks again on reopening, even if this model stayed for
    /// a job's notice. Work started by the closed screen cannot restore it.
    /// A Vault original's decrypted bytes and viewing copy go too
    /// (#1091 Decision 24).
    func closeOriginal() {
        originalUnlock = nil
        originalUnlockGeneration += 1
        session.closeOriginal()
    }

    var importUnlockAction: @MainActor (String) async -> Void {
        let generation = originalUnlockGeneration
        return { password in
            guard self.originalUnlockGeneration == generation else { return }
            await self.unlock(password: password)
        }
    }

    var pdfUnlockAction: @MainActor (String) -> Bool {
        let generation = originalUnlockGeneration
        return { password in
            self.originalUnlockGeneration == generation && self.unlockOriginal(password: password)
        }
    }

    /// An Original finishing after its document closed cannot restore the unlock.
    var docxUnlockBinding: Binding<UnlockedDocx?> {
        let generation = originalUnlockGeneration
        return Binding(
            get: { self.originalUnlockGeneration == generation ? self.unlockedDocx : nil },
            set: { source in
                if self.originalUnlockGeneration == generation {
                    self.originalUnlock = source.map(OriginalUnlock.docx)
                }
            })
    }

    private func recognize(password: String?) async {
        waitingForSetup = nil
        let session = session
        let generation = originalUnlockGeneration
        let outcome = await jobs.run(.recognize, documentID: id, title: Self.recognizeTaskTitle) { observer in
            try session.recognize(observer: observer, password: password)
        }
        switch outcome {
        case .failed(CoreError.modelMissing):
            // Scans, photos and text-less PDFs need OCR. A locked one's
            // password opened it: the setup card takes the password card's
            // place, which asks again once the model is in.
            waitingForSetup = .recognize
            passwordPrompt = nil
            return
        case .failed(CoreError.needsPassword):
            passwordPrompt = .needed
            return
        case .failed(CoreError.wrongPassword):
            passwordPrompt = .wrong
            return
        case .finished(let finished):
            passwordPrompt = nil
            let docx = session.takeUnlockedDocx()
            if generation == originalUnlockGeneration {
                if let docx {
                    originalUnlock = .docx(docx)
                } else if let password {
                    // The first save kept the received file in the Vault:
                    // the finished snapshot's original is the one to open.
                    unlockOriginal(password: password, in: finished.original)
                }
            }
        case .cancelled, .failed, .busy:
            break
        }
        finish(outcome)
    }

    func findNames() async {
        // Done's work first (#1255): its edit scan, started after this scan,
        // would stop it, as a newer core job stops the one before, and its
        // snapshot, older than this scan's, would replace it. A Done tapped
        // meanwhile is waited for too.
        var waited = false
        while donesLeft > 0, let done = doneWork {
            waited = true
            await done.value
        }
        // Edit again, or another job, meanwhile.
        if waited, let reason = findNamesAgainBlockedReason {
            say(reason, symbol: "hourglass")
            return
        }
        waitingForSetup = nil
        let session = session
        let outcome = await jobs.run(.scan, documentID: id, title: Self.findNamesTaskTitle) { observer in
            try session.scan(observer: observer)
        }
        if case .failed(CoreError.modelMissing) = outcome {
            waitingForSetup = .scan
            return
        }
        finish(outcome)
        // The scan's own save went into the Vault.
        checkSaved()
        // A scan that finds nothing says so, rather than going quietly to
        // Share (ADR 0087).
        if case .finished(let scanned) = outcome {
            let proposed = scanned.pendingCount
            if scanned.candidates.isEmpty {
                say(String(localized: "No names found. Select text to mark one."))
            } else if proposed > 0 {
                // Where to look next, the first time a reader sees the colours.
                say(String(localized: "\(proposed) to review: tap underlined text"), symbol: "text.magnifyingglass")
            }
        }
    }

    /// Download & continue: the job that asked for setup runs again.
    /// Not now on the document's setup card: Find names (or Recognize)
    /// returns as the primary action. Not now on the name finder's download
    /// marks what the rules find meanwhile, once (#1153); the document stays
    /// unscanned, so Find names can still download the name finder.
    func skipSetup() {
        let skipped = waitingForSetup
        waitingForSetup = nil
        guard skipped == .scan, !proposedRules, snapshot.phase == .unscanned else { return }
        proposedRules = perform(undoable: false) { try session.proposeRules() }
    }

    func continueAfterSetup() async {
        switch waitingForSetup {
        case .recognize: await recognize()
        case .scan: await findNames()
        case .install, nil: break
        }
    }

    /// Resume after mdoc left the screen: OCR keeps its finished pages, the
    /// scan reruns.
    func resume() async {
        guard let interruption else { return }
        jobs.dismissInterruption()
        switch interruption.kind {
        case .recognize: await recognize()
        case .scan: await findNames()
        case .install: break
        }
    }

    func cancelJob() {
        jobs.cancel()
    }

    private func finish(_ outcome: JobOutcome<DocumentSnapshot>) {
        switch outcome {
        case .finished(let snapshot):
            applyReview(snapshot)
            if let names = storedNames, snapshot.phase != nil {
                proposeStored(names)
            }
        case .cancelled:
            applyReview(session.snapshot())
        case .failed(let error):
            errorMessage = error.localizedDescription
            applyReview(session.snapshot())
        case .busy:
            errorMessage = String(localized: "Another job is running. Try again when it finishes.")
        }
    }

    // MARK: Review

    /// Review waits while this document's job runs: a scan whose text
    /// changed meanwhile is thrown away at the end (the core's rule, as on
    /// desktop), so a Replace now would cost the whole Find names. Says so
    /// and returns true when it waits.
    func reviewWaitsForJob() -> Bool {
        guard let job = runningJob else { return false }
        say(
            job.kind == .scan
                ? String(localized: "Finding names. Review when it finishes.")
                : String(localized: "Reading the document. Review when it finishes."),
            symbol: "hourglass")
        return true
    }

    /// A tap on a candidate: the review bar opens on it, or retargets in
    /// place when it is already up (ADR 0098).
    func open(_ candidate: CandidateID) {
        guard !reviewWaitsForJob() else { return }
        showTextForReview()
        select(candidate)
    }

    /// The first proposal after the one under review, wrapping around.
    func reviewNext() {
        updateReview { $0.reviewNext() }
    }

    /// Returns whether the decision was made: false while a job runs, or
    /// when the core refused it (its message shows).
    @discardableResult
    func decide(_ candidate: CandidateID, _ decision: Decision, scope: Scope) -> Bool {
        guard !reviewWaitsForJob(), decision != .keep || offersKeep else { return false }
        return perform { try session.decide(candidate, decision, scope: scope) }
    }

    @discardableResult
    func decide(identity: IdentityID, _ decision: Decision) -> Bool {
        guard let first = snapshot.mentions(of: identity).first else { return false }
        return decide(first.id, decision, scope: .all)
    }

    /// False when nothing was done, and why shows.
    @discardableResult
    func replaceAllPending() -> Bool {
        guard !reviewWaitsForJob() else { return false }
        let before = snapshot.replacedCount
        let wasReviewing = isReviewing
        let replaced = perform { try session.replaceAllPending() }
        // One tap changed them all: says so, with Undo (ADR 0098).
        let done = snapshot.replacedCount - before
        if replaced && done > 0 {
            if wasReviewing && snapshot.pendingCount == 0 { endReview() }
            toast = ToastMessage(
                text: snapshot.refused ?? String(localized: "\(done) replaced") + leftToReview(),
                actionTitle: String(localized: "Undo"), action: { [weak self] in self?.undoTapped() })
        } else if replaced, let refused = snapshot.refused {
            toast = ToastMessage(text: refused)
        } else if replaced && snapshot.pendingCount > 0 {
            beginReview()
        }
        return replaced
    }

    // MARK: Hand-off

    /// Copy for AI to the clipboard.
    func copyForAI(to pasteboard: @escaping @MainActor (String) -> Void) {
        do {
            let handOff = try session.copyForAI()
            pasteboard(handOff.text)
            say(String(localized: "Copied for AI"))
            onChange()
        } catch {
            refused(error) { [weak self] in self?.copyForAI(to: pasteboard) }
        }
    }

    /// Share Copy for AI's text, as text or as a `.md` file. Save to Files
    /// gets the file either way. The file stays until the next share or
    /// launch: an app such as Telegram reads it after the sheet closes.
    /// As text, the sheet's subject and preview title are the file's
    /// neutral name without `.md`, as Android's are: never the document's
    /// title, which may hold names as written (#1188, #1205).
    func share(asFile: Bool) {
        do {
            let handOff = try session.copyToShare()
            storage.clear(.handOff)
            let url = try storage.write(Data(handOff.text.utf8), named: Self.safeFileName(handOff.fileName), in: .handOff)
            if asFile {
                share = ShareItems(items: [url])
            } else {
                let title = url.deletingPathExtension().lastPathComponent
                share = ShareItems(items: [TitledText(text: handOff.text, title: title, file: url)])
            }
            onChange()
        } catch {
            refused(error) { [weak self] in self?.share(asFile: asFile) }
        }
    }

    func clearNotice() {
        notice = nil
    }

    func say(_ text: String, symbol: String = "checkmark.circle.fill") {
        notice = text
        noticeSymbol = symbol
    }

    /// The notice is on screen: VoiceOver says it, and it goes once it has
    /// been up long enough to read. The screen runs this while the notice
    /// shows, so a notice said while the review bar covers it, or before the
    /// document shows, waits to be seen; a newer notice cancels the wait.
    func noticeShown(_ text: String) async {
        UIAccessibility.post(notification: .announcement, argument: text)
        // timing: how long a notice stays to be read, not a wait for an event (ADR 0099)
        do { try await Task.sleep(for: Self.noticeDuration(text)) } catch { return }
        if notice == text { notice = nil }
    }

    /// How long a notice stays: two seconds, up to four for a sentence.
    static func noticeDuration(_ text: String) -> Duration {
        .seconds(min(4, max(2, Double(text.count) / 12)))
    }

    static func safeFileName(_ name: String) -> String {
        let cleaned = name.components(separatedBy: CharacterSet(charactersIn: "/:\\")).joined(separator: "-")
        return cleaned.isEmpty ? "document.md" : cleaned
    }

    // MARK: Restore

    /// Paste or Type a reply: restores it with this document's Project and
    /// opens it.
    func restore(reply: String) {
        let trimmed = reply.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        // A restore that fails keeps the sheet's text and the banner, even
        // with an earlier reply to show.
        guard perform({ try session.restoreReply(reply) }), snapshot.reply != nil else { return }
        showsReplySheet = false
        // The answer Ask AI waited for is in, however it came.
        replyOffer = nil
        show(.reply)
    }

    /// The restored reply, as the hand-off bar copies it on the Reply tab.
    func copyReply(to pasteboard: (String) -> Void) {
        guard let reply = snapshot.reply else { return }
        pasteboard(reply.restored.text)
        say(String(localized: "Copied reply"))
    }

    func shareReply() {
        guard let reply = snapshot.reply else { return }
        // Not this document's title: the reply may answer another one.
        share = ShareItems(items: [TitledText(text: reply.restored.text, title: String(localized: "Reply"))])
    }

    /// The Reply pane shows another of the document's saved replies.
    func showReply(_ id: ReplyID) {
        applyReview(session.showReply(id))
    }

    /// The names the unrecognized `alias` of saved reply `reply` may be given
    /// there; none when they can't be read.
    func replyChoices(_ reply: ReplyID, _ alias: String) -> [AliasChoice] {
        (try? session.replyChoices(reply, alias: alias)) ?? []
    }

    /// `alias` reads `name` in saved reply `reply` alone (#1785).
    func assignReplyAlias(_ reply: ReplyID, _ alias: String, name: String) {
        perform { try session.assignReplyAlias(reply, alias: alias, name: name) }
    }

    /// Remove reply: the reply shown is deleted from the Vault, and the
    /// pane shows the newest one left, or the text when none is.
    func clearReply() {
        perform { try session.clearReply() }
    }

    // MARK: Notes (#1091 Decision 3)

    /// The document's notes as the core holds them.
    var notes: String { session.notes() }

    /// Typed in Notes; saved once typing pauses.
    func setNotes(_ notes: String) {
        do {
            try session.setNotes(notes)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    /// Notes closed: what was typed is saved now, not after the pause.
    func saveNotes() {
        do {
            try session.saveChanges()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    // MARK: Identities

    /// iPad's right pane beside the text: the original or the reply.
    var hasRightPane: Bool { hasOriginal || snapshot.reply != nil }

    /// Where Identities shows in this window (`DocumentLayout`).
    var identitiesPlacement: IdentitiesPlacement {
        layout.identities(hasRightPane: hasRightPane)
    }

    /// Identities show now, wherever they show.
    var identitiesShowing: Bool {
        identitiesPlacement == .drawer ? identitiesDrawerOpen : wantsIdentities
    }

    /// Opens or closes Identities as the user asked; in a compact window
    /// that is the drawer. In the right column they cover the reply, so the
    /// hand-off bar goes back to acting on the document, the text in view.
    func showIdentities(_ show: Bool) {
        // Hidden while editing (ADR 0110): no button, no edge swipe.
        if show && isEditing { return }
        let placement = identitiesPlacement
        if show && placement == .column && pane == .reply { pane = .text }
        let drawerOpen = show && placement == .drawer
        wantsIdentities = show
        guard drawerOpen != identitiesDrawerOpen else { return }
        // The drawer slides as the sidebar does, from every way in or out:
        // the toolbar button, the bar's count, a row, the panel's own
        // gestures (ADR 0116). Reduce Motion: the drawer fades.
        withAnimation(Motion.move(reduced: UIAccessibility.isReduceMotionEnabled)) {
            identitiesDrawerOpen = drawerOpen
        }
    }

    /// Shows `pane`. In the right column a pane takes Identities' place.
    func show(_ pane: Pane) {
        if identitiesPlacement == .column {
            wantsIdentities = false
            // A pane chosen while editing keeps the column: Done leaves it.
            if isEditing && pane != .text { identitiesBeforeEditing = false }
        }
        self.pane = pane
    }

    /// The document shows in a window of `layout`: on appearing, after a
    /// rotation, a size-class change or a narrowing window.
    func windowChanged(to layout: DocumentLayout) {
        self.layout = layout
        settleIdentities()
    }

    /// Where Identities shows changed (the window, or a right pane coming
    /// or going): the drawer closes, so a window that narrows never opens
    /// it over the text (#674). Entering a regular window shows the
    /// inspector unless the document waits for recognition; turning between
    /// the inspector and the right column (a rotation, a reply restored)
    /// shows the original in the column and the list in the inspector.
    private func settleIdentities() {
        let placement = identitiesPlacement
        guard placement != settledPlacement else { return }
        defer { settledPlacement = placement }
        identitiesDrawerOpen = false
        switch (settledPlacement, placement) {
        case (_, .drawer):
            break
        case (nil, .inspector), (.drawer, .inspector):
            if snapshot.phase != nil { wantsIdentities = true }
        case (nil, .column), (.drawer, .column):
            break
        case (_, .inspector):
            wantsIdentities = true
        case (_, .column):
            wantsIdentities = false
        }
        if isEditing && wantsIdentities {
            // Wanted, but hidden until Done (ADR 0110).
            identitiesBeforeEditing = true
            wantsIdentities = false
        }
    }

    /// Edit mode begins: Identities go, the drawer closed and the iPad
    /// column or inspector given back to the Original (ADR 0110).
    func hideIdentitiesForEditing() {
        identitiesBeforeEditing = wantsIdentities && identitiesPlacement != .drawer
        wantsIdentities = false
        guard identitiesDrawerOpen else { return }
        withAnimation(Motion.move(reduced: UIAccessibility.isReduceMotionEnabled)) {
            identitiesDrawerOpen = false
        }
    }

    /// Done: Identities come back where they showed in a regular window.
    /// The iPhone drawer stays shut, over the text it would cover.
    func restoreIdentitiesAfterEditing() {
        defer { identitiesBeforeEditing = false }
        guard identitiesBeforeEditing, identitiesPlacement != .drawer else { return }
        showIdentities(true)
    }

    // MARK: Helpers

    func refresh() {
        applyReview(session.snapshot())
        checkSaved()
    }

    /// The Original pane reads the Vault's original once the received file
    /// is gone. The rest of the snapshot stays: typing may go on.
    func showStoredOriginal() {
        guard snapshot.original.isReceived else { return }
        snapshot.original = session.snapshot().original
    }

    /// The text shows the Project's names as they are now (#1696): a
    /// change made since, here or elsewhere, applied as the core's snapshot
    /// with Undo and the edits as they were. A table that can't be read
    /// leaves the document as it shows; the names list says why. In edit
    /// mode it waits for Done: the keyboard's marked text and the link
    /// sheet hold ranges of the text as it was (Codex on #1702).
    func followNames() {
        guard !isEditing else {
            followsAfterEditing = true
            return
        }
        followsAfterEditing = false
        guard let followed = try? session.followNames() else {
            // Its reply may name somebody who isn't in its text.
            if snapshot.reply != nil { refresh() }
            return
        }
        applyReview(followed)
    }

    /// A follow asked in edit mode, made at Done.
    @ObservationIgnored var followsAfterEditing = false

    /// After a change here that may have changed the Project's names (a
    /// review action, its Undo or Redo): the other open documents follow
    /// it (#1696).
    @ObservationIgnored var namesMayHaveChanged: (@MainActor (DocumentViewModel) -> Void)?

    /// Shows what is wrong with the damaged document a refusal names.
    @ObservationIgnored var showDamaged: (@MainActor (LibraryDocument) -> Void)?

    /// The one change runner: runs a core change, shows the new snapshot
    /// (the review bar follows it) and, when the change made an undo step,
    /// mirrors it on the window's undo stack. A failure shows its message
    /// and returns false; with `rethrowing` it is handed back instead, to a
    /// caller that shows it its own way (Rename). `undoable` is false for changes that make no step of their own
    /// (undo and redo, a dismissed hint, stored proposals).
    @discardableResult
    func change(
        undoable: Bool = true, rethrowing: Bool = false, _ body: () throws -> DocumentSnapshot
    ) throws -> Bool {
        let before = snapshot.undoStep?.id
        do {
            applyReview(try body())
        } catch {
            // It may show what another window did, all the same.
            applyReview(session.snapshot())
            if rethrowing { throw error }
            errorMessage = error.localizedDescription
            return false
        }
        namesMayHaveChanged?(self)
        // Words this Replace left as they are, and why.
        if undoable, let refused = snapshot.refused { toast = ToastMessage(text: refused) }
        if undoable && snapshot.canUndo && snapshot.undoStep?.id != before {
            registerSystemUndo()
            if isReviewing { updateReview { $0.changed() } }
        }
        return true
    }

    /// `change` for a caller that lets it show its errors: it never throws.
    @discardableResult
    func perform(undoable: Bool = true, _ body: () throws -> DocumentSnapshot) -> Bool {
        (try? change(undoable: undoable, body)) ?? false
    }

    /// One transition of the review bar, given the hints still to teach.
    /// Written only when it changed, so views reading the bar redraw only
    /// then.
    @discardableResult
    func updateReview<T>(_ transition: (inout ReviewState) -> T) -> T {
        var state = review
        state.setTeachable(ReviewHint.teachable)
        let result = transition(&state)
        if state != review { review = state }
        return result
    }

    func applyReview(_ new: DocumentSnapshot) {
        // The draft was of the text before this change; a snapshot of the
        // same text and history (discovery, a job's tick) keeps it.
        if new.textRevision != snapshot.textRevision || new.undoStep != snapshot.undoStep { wordsFix = nil }
        // Nor one whose name's wording changed since: a Forget elsewhere
        // leaves the text as it is, and no wording of it in a draft (#1732).
        if let fix = wordsFix, new.candidate(fix.candidate)?.original != snapshot.candidate(fix.candidate)?.original {
            wordsFix = nil
        }
        // The record is of the text before this change until it saves.
        if new.textRevision != snapshot.textRevision || new.undoStep != snapshot.undoStep
            || new.phase != snapshot.phase {
            savedRefusal = nil
        }
        // Undo starts anew where another window changed the document.
        if !new.canUndo && !new.canRedo && systemUndoSteps > 0 {
            systemUndo?.removeAllActions(withTarget: self)
            systemUndoSteps = 0
        }
        snapshot = new
        // The snapshot is the core's latest: typing's own answers are older.
        typing.settled(at: new)
        var state = review
        state.apply(new)
        if state != review { review = state }
        if new.reply == nil && pane == .reply {
            pane = .text
        }
        // An original that went (pages picked together keep none once
        // saved) leaves no pane to show: the text comes back (review 2).
        if new.original == .none && pane == .original {
            pane = .text
        }
        settleIdentities()
        onChange()
    }
}
