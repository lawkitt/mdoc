import MdocFFI
import PDFKit
import SwiftUI
import UIKit

/// One document: Text and Original switch on iPhone, from the panes' row
/// under the bar (ADR 0111), and sit side by side on iPad, with the
/// Identities list beside the text there. In a narrow iPad
/// window (portrait) Identities take the Original's place instead of a third
/// column (ADR 0087). Where Identities show comes from the window's
/// `DocumentLayout`; whether they are wanted, from the model.
struct DocumentScreen: View {
    @Bindable var model: DocumentViewModel
    let setup: SetupViewModel
    @Environment(\.documentLayout) private var layout
    @Environment(\.undoManager) private var undoManager
    @Environment(\.showSidebar) private var showSidebar
    @Environment(\.hideSidebar) private var hideSidebar
    @Environment(\.appModel) private var app
    @Environment(\.preferences) private var preferences
    /// The moon's bounces, one each time its hint appears.
    @State private var darkPageBounces = 0
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.scenePhase) private var scenePhase

    private var isRegular: Bool { layout.isRegular }
    @State private var screenHeight: CGFloat = 800
    @State private var screenWidth: CGFloat = 0
    /// The long press's Same as… with a long list: the searchable picker.
    @State private var sameAsCandidate: CandidateID?
    /// This screen, for the window's undo: a size-class change builds a new
    /// one for the same document (#672).
    @State private var screenID = UUID()
    /// The text's ↑ control.
    @State private var textViewport = PageViewport()
    /// The saved reply a promoted document came from, shown restored.
    @State private var shownFromReply: SavedReply?
    /// Promote to Document from that sheet, once it has closed.
    @State private var promoting: ReplyID?

    private var hasRightPane: Bool { model.hasRightPane }

    /// Identities show in the right column rather than as an inspector.
    private var identitiesInPane: Bool { model.identitiesPlacement == .column }

    var body: some View {
        content
            // Pinned: the text scrolls under the row, never with it.
            .safeAreaBar(edge: .top, spacing: 0) { panesRow }
            .navigationTitle(model.snapshot.title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { toolbar }
            // Above the bottom bar, never over its buttons.
            .toast($model.toast)
            .safeAreaInset(edge: .bottom) { bottomBar }
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { screenHeight = $0 }
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { screenWidth = $0 }
            // Only beside a standing sidebar (a wide iPad): elsewhere the
            // screen sits in the drawer's hosting controller, where an
            // inspector, even closed, reset its child's traits on every
            // update without end; a narrow iPad's stands beside the drawer
            // (RootView, ADR 0114).
            .modifier(RegularInspector(isOn: layout.sidebarStands, isPresented: inspectorBinding) {
                identities
                    .inspectorColumnWidth(min: 260, ideal: 320, max: 420)
                    .reviewSheetDetents()
            })
            .sheet(isPresented: $model.showsFind) {
                FindSheet(model: model)
            }
            .sheet(item: $model.commentSheet) { shown in
                // While the sheet closes the state is already nil: the
                // sheet keeps showing what it showed, never unwrapping nil.
                CommentSheet(state: Binding(
                    get: { model.commentSheet ?? shown },
                    set: { model.commentSheet = $0 }))
            }
            // The sheet steps through the Original's comments: Text, where
            // one pane shows at a time, closes it.
            .onChange(of: model.pane) { _, _ in
                if !isRegular && model.pane != .original { model.commentSheet = nil }
            }
            // "Not on the page" opens over Text too: stepping to a thread on
            // the page shows the Original, where its passage is.
            .onChange(of: model.commentSheet?.thread?.id) { _, id in
                guard let sheet = model.commentSheet, let id, !sheet.unplaced.contains(id),
                    !isRegular, model.pane != .original else { return }
                model.show(.original)
            }
            .sheet(item: $model.linkDraft) { draft in
                LinkSheet(draft: draft)
            }
            .sheet(item: Binding(get: { sameAsCandidate.map(PickerSource.init) }, set: { if $0 == nil { sameAsCandidate = nil } })) {
                sameAsPicker($0.id)
            }
            .sheet(isPresented: $model.showsNotes) {
                NotesSheet(model: model)
            }
            .sheet(item: $shownFromReply, onDismiss: promoteFromSheet) { reply in
                if let app {
                    SavedReplySheet(reply: reply, restored: app.library.restore(reply.id)) {
                        promoting = reply.id
                    }
                }
            }
            .sheet(isPresented: $model.showsReplySheet) {
                TypeReplySheet(projectName: model.snapshot.projectName) { reply in
                    model.restore(reply: reply)
                }
            }
            // A reply saved through Restore with mdoc from this share sheet
            // shows once it closes.
            .sheet(item: $model.share, onDismiss: { app?.takeInChanges() }) { items in
                ActivityView(items: items.items)
            }
            // Ask AI: its end starts the wait for the AI app's answer.
            .sheet(item: $model.askAIShare, onDismiss: { app?.takeInChanges() }) { items in
                ActivityView(
                    items: items.items, excluded: DocumentViewModel.askAIExcludedActivities,
                    onActivity: { model.askAIFinished(activity: $0) })
            }
            // Back from the AI app, "Paste reply?" shows (`+AskAI`).
            .onChange(of: scenePhase) { _, phase in
                switch phase {
                case .background: model.appLeft()
                case .active: model.appReturned()
                default: break
                }
            }
            // Copy for AI or Share refused on a tap: why, and its step (#1209).
            .alert(
                Text(model.refusal?.reason ?? ""),
                isPresented: Binding(get: { model.refusal != nil }, set: { if !$0 { model.refusal = nil } }),
                presenting: model.refusal
            ) { refusal in
                if let step = model.step(for: refusal) {
                    Button(step.title) { model.take(step) }
                }
                Button(refusal.dismissTitle, role: .cancel) { model.refusal = nil }
            } message: { refusal in
                Text(refusal.detail)
            }
            .alert(
                "Something went wrong",
                isPresented: Binding(get: { model.errorMessage != nil }, set: { if !$0 { model.errorMessage = nil } }),
                presenting: model.errorMessage
            ) { _ in
                Button("OK") { model.errorMessage = nil }
            } message: { message in
                Text(message)
            }
            .onAppear {
                // The window's undo holds this document's steps only (#672).
                model.attachSystemUndo(undoManager, for: screenID)
                model.refresh()
                // A names change made while it didn't show (#1696).
                model.followNames()
            }
            .onDisappear {
                // Leaving the document ends edit mode; its save follows (ADR 0109).
                model.doneEditing()
                model.detachSystemUndo(for: screenID)
            }
            // Where Identities show follows the window (ADR 0104).
            .onChange(of: layout, initial: true) { _, layout in model.windowChanged(to: layout) }
    }

    private var identities: some View {
        IdentitiesPanel(model: model)
    }

    /// A marker or passage on the Original: the comment sheet at its
    /// thread, the sheet already up showing it in place.
    private func openComment(_ threadID: String) {
        guard let comments = model.originalComments else { return }
        model.commentSheet = CommentSheetState(comments, at: threadID)
    }

    /// The inspector stays closed while Identities show in the right column.
    /// On iPhone Identities is the right-hand drawer
    /// (`IdentitiesPanel.drawer`), so the inspector, a sheet there, stays
    /// closed.
    private var inspectorBinding: Binding<Bool> {
        Binding(
            get: { model.identitiesPlacement == .inspector && model.wantsIdentities },
            set: { model.showIdentities($0) })
    }


    // MARK: Panes

    @ViewBuilder
    private var content: some View {
        if isRegular && hasRightPane {
            HStack(spacing: 0) {
                textPane
                Divider()
                if identitiesInPane && model.wantsIdentities {
                    identities
                } else if model.pane == .reply, let reply = model.snapshot.reply {
                    ReplyPane(
                        reply: reply, replies: model.snapshot.replies, onShow: model.showReply,
                        onPromote: promote(reply), onClear: model.clearReply,
                        choices: model.replyChoices, onAssign: { model.assignReplyAlias($0, $1, name: $2) })
                } else {
                    originalPane()
                }
            }
        } else {
            // The text stays under the Original and the reply, so its view,
            // its place, caret and selection survive the switch (ADR 0110).
            ZStack {
                textPane
                    .opacity(textShows ? 1 : 0)
                    .allowsHitTesting(textShows)
                    .accessibilityHidden(!textShows)
                switch model.pane {
                case .text:
                    EmptyView()
                case .original:
                    // With no bar under it, the page runs to the screen's
                    // bottom edge; its scroll keeps the home indicator clear.
                    originalPane(reachesBottom: model.originalCoversText && model.runningJob == nil)
                case .reply:
                    if let reply = model.snapshot.reply {
                        ReplyPane(
                            reply: reply, replies: model.snapshot.replies, onShow: model.showReply,
                            onPromote: promote(reply), onClear: model.clearReply,
                            choices: model.replyChoices, onAssign: { model.assignReplyAlias($0, $1, name: $2) })
                    }
                }
            }
        }
    }

    /// Promote to Document asked for in the reply sheet that just closed.
    private func promoteFromSheet() {
        guard let reply = promoting else { return }
        promoting = nil
        app?.promote(reply)
    }

    /// Promote to Document of the reply the pane shows (#1091 Decision 3).
    private func promote(_ reply: ReplySnapshot) -> (() -> Void)? {
        guard let app, let id = reply.id else { return nil }
        return { app.promote(id) }
    }

    private func originalPane(reachesBottom: Bool = false) -> some View {
        OriginalView(
            original: model.snapshot.original, unlockedDocx: model.docxUnlockBinding,
            importPending: model.snapshot.phase == nil, jobRuns: model.runningJob != nil,
            reachesBottom: reachesBottom,
            onComments: { model.originalComments = $0 },
            activeComment: model.commentSheet?.thread?.id,
            onOpenComment: openComment,
            unlockedPDF: model.unlockedOriginal, importPrompt: model.passwordPrompt,
            importCardInPane: model.originalCoversText && model.runningJob == nil,
            onImportUnlock: model.importUnlockAction, onUnlockPDF: model.pdfUnlockAction,
            onDarkPageHint: bounceDarkPage)
    }

    /// The Original is in view, with a page to show: its pane on iPhone;
    /// on iPad the right column whenever it holds neither Identities nor
    /// the reply, as `content` lays it out.
    private var originalShows: Bool {
        guard model.snapshot.original != .none else { return false }
        if isRegular && hasRightPane {
            return !(identitiesInPane && model.wantsIdentities)
                && !(model.pane == .reply && model.snapshot.reply != nil)
        }
        return model.pane == .original
    }

    /// The Original's Dark page, offered while the app is dark.
    private var darkPage: DarkPageState {
        DarkPageState(preference: preferences.darkPage, colorScheme: colorScheme)
    }

    /// The Dark page button shows: an Original in view while the app is dark.
    private var offersDarkPage: Bool {
        originalShows && darkPage.offered
    }

    /// The moon bounces each time its hint appears, a moment after, so a
    /// moon put on screen with the hint bounces too.
    private func bounceDarkPage() {
        Task {
            // timing: a beat after the moon shows, so it is on screen to bounce (#1070)
            try? await Task.sleep(for: .milliseconds(400))
            darkPageBounces += 1
        }
    }

    /// The page theme button over the Original (#1070): the moon, filled
    /// while the page is dark. It bounces as its hint shows (the capsule
    /// over the page), and a tap teaches what the hint would have.
    @ViewBuilder
    private var darkPageButton: some View {
        if offersDarkPage {
            Button {
                preferences.darkPage.toggle()
                ReviewHint.darkPage.learn()
            } label: {
                Label("Dark page", systemImage: preferences.darkPage ? "moon.fill" : "moon")
                    .contentTransition(.symbolEffect(.replace))
            }
            .symbolEffect(.bounce, options: .nonRepeating, value: darkPageBounces)
            .accessibilityValue(preferences.darkPage ? Text("On") : Text("Off"))
            .accessibilityAddTraits(.isToggle)
            .accessibilityIdentifier("dark-page")
        }
    }

    /// The text is in view: always beside the right pane, and on iPhone
    /// while the switch shows it.
    private var textShows: Bool {
        (isRegular && hasRightPane) || model.pane == .text || (model.pane == .reply && model.snapshot.reply == nil)
    }

    /// The text view shows: edit mode, a read document's text, or a read
    /// document with none left (emptied by editing), so typing can go on
    /// (ADR 0109). One branch, so a change of mode keeps the same view
    /// (ADR 0110).
    private var showsTextView: Bool {
        model.isEditing || !model.snapshot.markdown.isEmpty || model.snapshot.phase != nil
    }

    /// The notice cards over the text, or over its placeholder while a
    /// stopped job has left no text yet.
    private var textPane: some View {
        VStack(spacing: 0) {
            noticeCards
            textPaneContent
                .frame(maxHeight: .infinity)
                .overlay(alignment: .bottomTrailing) { PageControlButton(viewport: textViewport) }
        }
    }

    @ViewBuilder
    private var textPaneContent: some View {
        if showsTextView {
            markdownTextView
        } else if model.importNotFinished {
            ContentUnavailableView(
                "Import not finished",
                systemImage: "doc.badge.clock",
                // The password card below is the way on, not Finish import.
                description: model.passwordPrompt == nil
                    ? Text("The import stopped before mdoc read the text. Finish import reads it now.")
                    : Text("The import stopped before mdoc read the text."))
        } else if !model.snapshot.kind.needsRecognition {
            ContentUnavailableView(
                "No text yet",
                systemImage: "doc.text",
                description: Text("mdoc is reading the file."))
        } else {
            ContentUnavailableView(
                "No text yet",
                systemImage: "text.viewfinder",
                description: model.snapshot.resumesOCR
                    ? Text("Recognition stopped. Finished pages are kept, and resuming reads the rest.")
                    : Text("mdoc reads the text when recognition runs."))
        }
    }

    /// The document's notice cards over its text: the partial import, which
    /// closes, and a job that stopped when mdoc left the screen, whose
    /// button is the way on. Not in edit
    /// mode, where the text is being typed.
    @ViewBuilder
    private var noticeCards: some View {
        let notice = model.isEditing || model.noticeClosed
            ? nil : model.snapshot.notice
        let interruption = model.isEditing ? nil : model.interruption
        if notice != nil || interruption != nil {
            VStack(spacing: Space.xs) {
                if let notice {
                    NoticeCard(message: Text(notice), onClose: {
                        withAnimation(Motion.move(reduced: reduceMotion)) { model.noticeClosed = true }
                    })
                    .accessibilityIdentifier("import-warning")
                }
                if let interruption {
                    InterruptionCard(kind: interruption.kind, isImport: model.importNotFinished) {
                        Task { await model.resume() }
                    }
                }
            }
            .padding(.horizontal, Space.m)
            .padding(.top, Space.xs)
            .transition(.opacity)
        }
    }

    private var markdownTextView: some View {
        MarkdownTextView(
            snapshot: model.shownSnapshot,
            selected: model.reviewing,
            scoped: model.scopedMentions,
            reveal: model.review.reveal,
            rendered: !preferences.showsSource,
            serif: preferences.serif,
            onCandidate: { model.open($0) },
            onReplace: { model.markSelection($0) },
            hideTarget: { model.hideTarget(for: $0) },
            onHideAs: { model.markSelection($0, as: $1) },
            wordsFix: model.wordsFix.map(WordsFixRequest.init),
            wordsFixActions: WordsFixActions(model),
            onReviewNext: { model.reviewNext() },
            onMenu: { model.menuOpened(on: $0) },
            menu: { id in CandidateMenu.configuration(for: id, model: model) { sameAsCandidate = $0 } },
            edit: model.isEditing ? EditActions(model) : nil,
            findBar: model.findBarRequest,
            shown: textShows,
            viewport: textViewport,
            selectionCopy: SelectionCopyActions(model))
    }

    /// Edit is offered while the text shows, in live preview or with Show
    /// Markdown on; Done ends edit mode (ADR 0109).
    private var offersEdit: Bool {
        model.hasEditableText && (isRegular || model.pane == .text)
    }

    /// Done: a tinted checkmark in its own capsule, the confirm style of
    /// iOS 26 (ADR 0110).
    private var doneButton: some View {
        Button {
            model.doneEditing()
        } label: {
            Label("Done editing", systemImage: "checkmark")
                .fontWeight(.semibold)
                // The system's white vanishes on dark mode's near-white ink.
                .foregroundStyle(Color.onAccent)
        }
        .primaryGlass()
        .keyboardShortcut("e", modifiers: .command)
        .accessibilityLabel(Text("Done editing"))
        .accessibilityHint(Text("Back to reviewing names. Your changes are saved."))
        .accessibilityIdentifier("done-editing")
    }

    @ViewBuilder
    private var editButton: some View {
        if offersEdit {
            Button {
                model.enterEditMode()
            } label: {
                Label("Edit", systemImage: "pencil")
            }
            .keyboardShortcut("e", modifiers: .command)
            // Waiting for a job: it says why when tapped (ADR 0109).
            .foregroundStyle(model.editBlockedReason == nil ? Color.accentColor : Color.secondary)
            .accessibilityLabel(Text("Edit text"))
            .accessibilityHint(model.editBlockedReason.map { Text($0) } ?? Text("Edits the document's text."))
            .accessibilityIdentifier("edit-button")
        }
    }

    private struct PickerSource: Identifiable {
        let id: CandidateID
    }

    @ViewBuilder
    private func sameAsPicker(_ id: CandidateID) -> some View {
        if let candidate = model.snapshot.candidate(id) {
            SameAsPicker(
                source: candidate.original, targets: model.sameAsTargets(for: candidate, scope: .all),
                categoryLabel: candidate.category.label) { target in
                model.select(id)
                model.sameAs(target)
            }
        }
    }

    /// The panes the row offers in this window.
    private var panes: [DocumentViewModel.Shown] { model.panes(in: layout) }

    /// The panes' row, pinned under the navigation bar, only with more
    /// than one pane (ADR 0111). In edit mode too: the Original is what
    /// recognized text is checked against.
    @ViewBuilder
    private var panesRow: some View {
        if panes.count > 1 {
            PanesRow(panes: panes, selection: paneBinding, natural: isRegular)
        }
    }

    /// The document's one menu, under its title (ADR 0114), in groups:
    /// finding, how the pane shows (Show Markdown on the text; comments
    /// and Dark page on the Original), what leaves mdoc, the file, Delete.
    @ViewBuilder
    private var titleMenu: some View {
        let document = app.flatMap { $0.library.document(model.id) }
        Section {
            Button {
                // Editing: the system find bar, with Replace (ADR 0109).
                if model.isEditing { model.findBarRequest += 1 } else { model.showsFind = true }
            } label: {
                Label("Find in document", systemImage: "magnifyingglass")
            }
            .disabled(model.snapshot.markdown.isEmpty)
            .accessibilityIdentifier("find-in-document")
            if model.offersFindNamesAgain {
                // Only outside edit mode, the same job as Find names (ADR 0109).
                Button {
                    Task { await model.findNamesAgain() }
                } label: {
                    Label("Find names again", systemImage: "text.magnifyingglass")
                    if let reason = model.findNamesAgainBlockedReason {
                        Text(reason)
                    }
                }
                .disabled(model.findNamesAgainBlockedReason != nil)
                .accessibilityHint(Text("Looks for names in the text as it is now, typed text too."))
                .accessibilityIdentifier("find-names-again")
            }
        }
        Section {
            // The source as Copy for AI sends it, markers dimmed (ADR 0096):
            // the text's alone, so not over the Original (#1036).
            if textShows {
                Toggle(isOn: Bindable(preferences).showsSource) {
                    Label("Show Markdown", systemImage: "number")
                }
                .accessibilityIdentifier("show-markdown")
            }
            // The original's comments, in place of a bar over the page:
            // app-wide, on by default.
            if let comments = model.originalComments, !comments.all.isEmpty {
                Toggle(isOn: Bindable(preferences).showsComments) {
                    Label("Show comments", systemImage: "text.bubble")
                    Text("\(comments.all.count) comments")
                }
                .accessibilityIdentifier("show-comments")
                if preferences.showsComments, !comments.unplaced.isEmpty {
                    Button {
                        model.commentSheet = CommentSheetState(comments, at: comments.unplaced.first?.id)
                    } label: {
                        Label("Not on the page (\(comments.unplaced.count))", systemImage: "doc.text")
                    }
                    .accessibilityHint(Text("Comments in a header, a footer or a passage the page doesn't mark."))
                    .accessibilityIdentifier("comments-not-on-page")
                }
            }
        }
        // The document's own notes, and the reply it was promoted from
        // (#1091 Decision 3).
        Section {
            // The core keeps notes with the document it has read: until
            // then nothing typed could be kept.
            Button {
                model.showsNotes = true
            } label: {
                Label("Notes", systemImage: "note.text")
                if model.snapshot.phase == nil {
                    Text("Once the document is read")
                }
            }
            .disabled(model.snapshot.phase == nil)
            .accessibilityIdentifier("document-notes")
            switch model.snapshot.promotedFrom {
            case .reply(let reply):
                Button {
                    shownFromReply = reply
                } label: {
                    Label("From AI reply", systemImage: "text.bubble")
                    Text(reply.title)
                }
                .accessibilityIdentifier("from-reply")
            case .deletedReply:
                Button {} label: {
                    Label("From a deleted AI reply", systemImage: "text.bubble")
                }
                .disabled(true)
                .accessibilityIdentifier("from-reply")
            case nil:
                EmptyView()
            }
        }
        // The review bar takes the action bar's place while reviewing, so
        // these are here too (ADR 0114).
        // Always listed; until the document is ready, disabled with why,
        // as Find names again is (ADR 0115), and the step that resolves it
        // after them (#1209).
        Section {
            let refusal = model.handOffRefusal
            let blocked = refusal?.reason
            if preferences.aiConnectorPreview {
                Button {
                    model.askAI()
                } label: {
                    Label("Ask AI", systemImage: "sparkles")
                    if let blocked {
                        Text(blocked)
                    }
                }
                .disabled(blocked != nil)
                .accessibilityIdentifier("ask-ai")
            }
            Button {
                model.copyForAI { UIPasteboard.general.string = $0 }
            } label: {
                Label("Copy for AI", systemImage: "doc.on.doc")
                if let blocked {
                    Text(blocked)
                }
            }
            .disabled(blocked != nil)
            .accessibilityIdentifier("copy-for-ai")
            if let app, let document {
                DocumentShareButton(app: app, document: document, blockedReason: blocked, alwaysListed: true)
            }
            if let refusal, let step = model.step(for: refusal) {
                let waits = step == .findNames ? model.findNamesAgainBlockedReason : nil
                Button {
                    model.take(step)
                } label: {
                    Label(step.title, systemImage: step.systemImage)
                    if let waits {
                        Text(waits)
                    }
                }
                .disabled(waits != nil)
                .accessibilityIdentifier("hand-off-step")
            }
        }
        if let app, let document {
            Section {
                DocumentFileItems(app: app, document: document)
            }
            Section {
                DocumentDeleteButton(app: app, document: document)
            }
        }
    }

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        if let showSidebar {
            SidebarButton(action: showSidebar)
        } else if let hideSidebar {
            HideSidebarButton(action: hideSidebar)
        }
        // Tapping the title: the document's menu, as in Claude. The title
        // truncates at its tail between ☰ and the trailing buttons, so they
        // keep their place (ADR 0110); the panes have their own row below
        // (ADR 0111).
        ToolbarItem(placement: .principal) {
            Menu {
                titleMenu
            } label: {
                VStack(spacing: 0) {
                    HStack(spacing: Space.xxs) {
                        Text(model.snapshot.title)
                            .font(.headline)
                            .lineLimit(1)
                            .truncationMode(.tail)
                            .frame(maxWidth: titleWidth)
                            .fixedSize(horizontal: false, vertical: true)
                        Image(systemName: "chevron.down")
                            .font(.caption2.weight(.bold))
                            .foregroundStyle(.secondary)
                            .accessibilityHidden(true)
                    }
                    .foregroundStyle(.primary)
                    // The left-out line: what the Markdown leaves out that
                    // no view shows, as quiet counts (never orange).
                    if let leftOut = model.snapshot.leftOut {
                        Label(leftOut, systemImage: "info.circle")
                            // A toolbar draws a Label as its icon alone; the
                            // line is the text (#960 phone check).
                            .labelStyle(.titleAndIcon)
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                            .truncationMode(.tail)
                            .frame(maxWidth: titleWidth)
                            .accessibilityIdentifier("left-out-line")
                    } else if let from = model.snapshot.promotedFrom {
                        // The way back is in the menu, as Open… is.
                        Label(from.label, systemImage: "text.bubble")
                            .labelStyle(.titleAndIcon)
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                            .frame(maxWidth: titleWidth)
                            .accessibilityIdentifier("from-reply-line")
                    }
                }
            }
            .accessibilityLabel(Text(model.snapshot.title))
            .accessibilityValue(Text(model.snapshot.leftOut ?? model.snapshot.promotedFrom?.label ?? ""))
            .accessibilityHint(Text("Find, show Markdown, notes, share, rename, move or delete the document."))
            .accessibilityIdentifier("title-menu")
        }
        if model.isEditing {
            // Editing: ☰, the title and the checkmark in its own capsule;
            // no Identities (ADR 0110, 0114). On iPad the Original stays
            // beside the text, and its moon with it.
            if offersDarkPage {
                ToolbarItem(placement: .topBarTrailing) {
                    darkPageButton
                }
                ToolbarSpacer(.fixed, placement: .topBarTrailing)
            }
            ToolbarItem(placement: .topBarTrailing) {
                doneButton
            }
        } else {
            // One capsule: the pencil and Identities (ADR 0114). Over the
            // Original neither: nothing there acts on names; the moon for
            // Dark page instead, while the app is dark (#1070).
            ToolbarItemGroup(placement: .topBarTrailing) {
                editButton
                if !model.originalCoversText {
                    Button {
                        model.showIdentities(!model.identitiesShowing)
                    } label: {
                        Label("Identities", systemImage: "person.text.rectangle")
                    }
                    .disabled(model.snapshot.identities.isEmpty && model.snapshot.phase != .ready)
                    .accessibilityIdentifier("identities-button")
                }
                darkPageButton
            }
        }
    }

    /// The title's widest, so it truncates at its tail in the room between
    /// ☰ and the trailing buttons (ADR 0110). The bar offers a title any
    /// width and centres it, and a toolbar item's place can't be read, so
    /// the room comes from the screen's width less the bar's fixed
    /// buttons: ☰ with its margin, and the trailing capsule (the review
    /// capsule 48 pt a button, edit mode's checkmark), a gap either side and
    /// the chevron. The buttons keep their size at every text size.
    private var titleWidth: CGFloat {
        let cap: CGFloat = isRegular ? 420 : 300
        guard screenWidth > 0 else { return isRegular ? 420 : 140 }
        let leading: CGFloat = 60
        let buttons: CGFloat = (offersEdit ? 1 : 0) + (model.originalCoversText ? 0 : 1) + (offersDarkPage ? 1 : 0)
        let trailing: CGFloat = model.isEditing ? 76 + (offersDarkPage ? 62 : 0) : buttons == 0 ? 16 : 16 + 14 + 48 * buttons
        return min(cap, max(60, screenWidth - leading - trailing - 2 * Space.xs - 22))
    }

    private var paneBinding: Binding<DocumentViewModel.Shown> {
        Binding(get: { model.shown(in: layout) }, set: { model.show($0) })
    }

    // MARK: Bottom bar

    @ViewBuilder
    private var bottomBar: some View {
        if model.isEditing {
            // Edit mode: no review bar and no Find names (ADR 0109); a
            // notice (the alias hint, what Undo undid) shows above the keys.
            if let notice = model.notice {
                noticeLabel(notice)
                    .padding(.vertical, 6)
            }
        } else if model.originalCoversText {
            // Over the Original nothing acts on names: only a running job's
            // progress stays, and Text brings the bar back as it was.
            if model.runningJob != nil {
                ActionBar(model: model)
                    .padding(.horizontal)
                    .padding(.vertical, 8)
                    .background(.bar)
            }
        } else if model.wordsFix != nil {
            // Fix the words (ADR 0114): its bar in the review bar's place.
            FixWordsBar(model: model)
        } else if model.isReviewing && model.runningJob == nil && !model.replyCoversText {
            // Not under a reply that covers the text: its bar acts on the
            // reply there (ADR 0111).
            ReviewBar(model: model, detailsHeight: ReviewBarMetrics.detailsHeight(screen: screenHeight))
                // The cards swipe sideways; no drawer opens from the bar (ADR 0114).
                .keepsSideSwipes()
        } else {
            actionBottomBar
        }
    }

    private func noticeLabel(_ notice: String) -> some View {
        Label(notice, systemImage: model.noticeSymbol)
            .font(.subheadline)
            // Grows with the bar's text, no further (see `layout`).
            .dynamicTypeSize(...DynamicTypeSize.accessibility2)
            .multilineTextAlignment(.center)
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .background(.thinMaterial, in: Capsule())
            .accessibilityIdentifier("notice")
            .task(id: notice) { await model.noticeShown(notice) }
    }

    private var actionBottomBar: some View {
        VStack(spacing: 8) {
            if let notice = model.notice {
                noticeLabel(notice)
            }
            if preferences.aiConnectorPreview && model.showsReplyBanner {
                ReplyBanner(
                    onPaste: { model.restore(reply: $0) }, onType: { model.showsReplySheet = true },
                    onClose: model.dismissReplyBanner)
            }
            if let prompt = model.passwordPrompt, model.runningJob == nil {
                PasswordCard(prompt: prompt, unlock: model.importUnlockAction)
            } else if let needs = model.setupNeeds, setup.isWorking || !setup.missing(needs).isEmpty {
                // The card's download, of the model this job needs, is the
                // one prominent button; Not now brings Find names back.
                SetupCard(model: setup, needs: needs, dismissible: true, onDismiss: { model.skipSetup() }) {
                    await model.continueAfterSetup()
                }
            } else {
                if model.showsBelowFloorNote {
                    BelowFloorNote(reason: setup.snapshot.belowFloor)
                } else if model.showsRulesOnlyNote, !setup.missing(.detector).isEmpty {
                    ActionNote(text: RulesOnly.note, identifier: "rules-only-note")
                } else if let minutes = model.scanEstimate {
                    ScanEstimateNote(minutes: minutes)
                }
                ActionBar(model: model)
            }
        }
        .padding(.horizontal)
        .padding(.vertical, 8)
        .background(.bar)
    }
}

/// `.inspector` only when `isOn`.
private struct RegularInspector<Inspector: View>: ViewModifier {
    let isOn: Bool
    @Binding var isPresented: Bool
    @ViewBuilder var inspector: () -> Inspector

    func body(content: Content) -> some View {
        if isOn {
            content.inspector(isPresented: $isPresented, content: inspector)
        } else {
            content
        }
    }
}
