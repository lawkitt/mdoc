import PhotosUI
import SwiftUI

/// The one place in the view tree that presents (ADR 0104): the navigator's
/// `presentation`, whatever screen asked for it, and the app's toast. Every
/// dialog and sheet binds to that one value, so only one shows at a time.
struct Presenter: ViewModifier {
    @Bindable var app: AppModel
    @State private var draft = ""
    @State private var photoItems: [PhotosPickerItem] = []

    private var navigator: Navigator { app.navigator }
    private var library: LibraryModel { app.library }

    func body(content: Content) -> some View {
        content
            .modifier(dialogs)
            .modifier(sheets)
            .fullScreenCover(isPresented: navigator.isPresenting { if case .intake(.scan) = $0 { true } else { false } }) {
                DocumentScanner { images in
                    navigator.dismiss()
                    app.receiveImages(images, scanned: true)
                } onCancel: {
                    navigator.dismiss()
                } onFail: { error in
                    // The error replaces the camera, which closes.
                    app.present(error)
                }
                .ignoresSafeArea()
            }
            .photosPicker(
                isPresented: navigator.isPresenting { if case .intake(.photos) = $0 { true } else { false } },
                selection: $photoItems, maxSelectionCount: 20, matching: .images)
            .onChange(of: photoItems) { _, items in
                guard !items.isEmpty else { return }
                photoItems = []
                Task {
                    // A photo Photos can't hand over stays in the batch as
                    // nil, so the importer says so instead of dropping it.
                    var images: [Data?] = []
                    for item in items {
                        images.append((try? await item.loadTransferable(type: Data.self)) ?? nil)
                    }
                    app.receiveImages(images, scanned: false)
                }
            }
            .fileImporter(
                isPresented: navigator.isPresenting { if case .intake(.files) = $0 { true } else { false } },
                allowedContentTypes: Importer.importTypes
            ) { result in
                switch result {
                case .success(let url): app.receiveFile(url)
                case .failure(let error): app.present(error)
                }
            }
            .toast(Binding(get: { app.toast }, set: { if $0 == nil, let id = app.toast?.id { app.toastEnded(id) } }))
    }

    private var dialogs: Dialogs { Dialogs(app: app, draft: $draft) }
    private var sheets: Sheets { Sheets(app: app) }
}

/// Rename…, New Project… and errors.
private struct Dialogs: ViewModifier {
    let app: AppModel
    @Binding var draft: String

    private var navigator: Navigator { app.navigator }

    private var renamingDocument: DocumentID? {
        if case .renameDocument(let id) = navigator.presentation { id } else { nil }
    }

    private var renamingProject: ProjectID? {
        if case .renameProject(let id) = navigator.presentation { id } else { nil }
    }

    private var movingToNewProject: DocumentID? {
        if case .moveToNewProject(let id) = navigator.presentation { id } else { nil }
    }

    private var error: String? {
        if case .error(let message) = navigator.presentation { message } else { nil }
    }

    private var restoringSample: DocumentID? {
        if case .restoreSample(let id) = navigator.presentation { id } else { nil }
    }

    private var repeatedImport: RepeatedImport? {
        if case .repeatedImport(let repeated) = navigator.presentation { repeated } else { nil }
    }

    func body(content: Content) -> some View {
        content
            .modifier(ProjectDialogs(app: app, draft: $draft))
            // An import of a file already in mdoc, in #1107's words.
            .alert(
                Text("“\(repeatedImport?.name ?? "")” is already in mdoc"),
                isPresented: navigator.isPresenting { if case .repeatedImport = $0 { true } else { false } },
                presenting: repeatedImport
            ) { repeated in
                Button("Open Existing") { app.openExisting(repeated) }
                Button("Import Again") { app.importAgain(repeated) }
                Button("Cancel", role: .cancel) { app.cancelImport(repeated) }
            } message: { _ in
                Text("Open the document you imported before, or import the file again as a new document.")
            }
            .alert("Rename document", isPresented: navigator.isPresenting { if case .renameDocument = $0 { true } else { false } }) {
                TextField("Title", text: $draft)
                    .accessibilityIdentifier("rename-field")
                Button("Cancel", role: .cancel) {}
                Button("Rename") {
                    if let id = renamingDocument { app.rename(id, to: draft) }
                }
            } message: {
                Text("Its names stay with it.")
            }
            .onChange(of: renamingDocument) { _, id in draft = id.flatMap { app.library.document($0)?.title } ?? "" }
            .alert("Rename Project", isPresented: navigator.isPresenting { if case .renameProject = $0 { true } else { false } }) {
                TextField("Name", text: $draft)
                Button("Cancel", role: .cancel) {}
                Button("Rename") {
                    if let id = renamingProject { app.renameProject(id, to: draft) }
                }
            }
            .onChange(of: renamingProject) { _, id in draft = app.library.projects.first { $0.id == id }?.name ?? "" }
            .alert("New Project", isPresented: navigator.isPresenting { if case .moveToNewProject = $0 { true } else { false } }) {
                TextField("Name", text: $draft)
                Button("Cancel", role: .cancel) {}
                Button("Move") {
                    if let id = movingToNewProject { app.move(id, to: .newProject(name: draft)) }
                }
                // A Project needs a name (#677).
                .disabled(draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            } message: {
                Text("The document leaves where it is for a new Project. Replies already sent still restore with the names they were sent with.")
            }
            .onChange(of: movingToNewProject) { draft = "" }
            // Try a sample on an edited sample (ADR 0109).
            .alert("Restore the sample?", isPresented: navigator.isPresenting { if case .restoreSample = $0 { true } else { false } }) {
                Button("Cancel", role: .cancel) {}
                Button("Restore", role: .destructive) {
                    if let id = restoringSample { app.restoreSample(id) }
                }
            } message: {
                Text("Your edits to it will be lost.")
            }
            .modifier(RefusalDialog(app: app))
            .modifier(DamagedQuestion(app: app))
            .alert(
                "Something went wrong",
                isPresented: navigator.isPresenting { if case .error = $0 { true } else { false } },
                presenting: error
            ) { _ in
                Button("OK") { navigator.dismiss() }
            } message: { message in
                Text(message)
            }
    }
}

/// A refused Share from a row's menu, in plain words; its step opens the
/// document and takes it (#1209).
private struct RefusalDialog: ViewModifier {
    let app: AppModel

    private var navigator: Navigator { app.navigator }

    private var refusal: (id: DocumentID, refusal: HandOffRefusal)? {
        if case .refusal(let id, let refusal) = navigator.presentation { (id, refusal) } else { nil }
    }

    func body(content: Content) -> some View {
        content.alert(
            Text(refusal?.refusal.reason ?? ""),
            isPresented: navigator.isPresenting { if case .refusal = $0 { true } else { false } },
            presenting: refusal
        ) { refused in
            if let step = app.step(for: refused.refusal, of: refused.id) {
                Button(step.title) { app.take(step, on: refused.id) }
            }
            Button(refused.refusal.dismissTitle, role: .cancel) { navigator.dismiss() }
        } message: { refused in
            Text(refused.refusal.detail)
        }
    }
}

/// A damaged document: why it doesn't open, and Delete, the one thing that
/// can be done with it here. mdoc's documents are in no backup of the phone.
private struct DamagedQuestion: ViewModifier {
    let app: AppModel

    private var document: LibraryDocument? {
        if case .damaged(let document) = app.navigator.presentation { document } else { nil }
    }

    private func title(_ document: LibraryDocument?) -> String {
        guard let title = document?.title, !title.isEmpty else {
            return String(localized: "mdoc can't open this document")
        }
        return String(localized: "mdoc can't open “\(title)”")
    }

    private func detail(_ document: LibraryDocument) -> String {
        var wrong = [String(localized: "Its file is damaged or gone, and mdoc's documents are not in device backups. If you still have the original file, you can import it again.")]
        if document.title.isEmpty {
            wrong.append(String(localized: "mdoc doesn't know which Project it belongs to. Until it opens again or is deleted, no Project's text goes to an AI."))
        }
        let goes = document.projectID == nil
            ? String(localized: "Deleting it also deletes its original and its AI replies. This cannot be undone.")
            : String(localized: "Deleting it also deletes its original and its AI replies. The Project's AI replies are kept. This cannot be undone.")
        return (wrong + [goes]).joined(separator: "\n\n")
    }

    func body(content: Content) -> some View {
        content.alert(
            Text(verbatim: title(document)),
            isPresented: app.navigator.isPresenting { if case .damaged = $0 { true } else { false } },
            presenting: document
        ) { document in
            Button("Delete", role: .destructive) { app.deleteDamaged(document) }
            Button("Cancel", role: .cancel) {}
        } message: { document in
            Text(verbatim: detail(document))
        }
    }
}

/// New Project and Delete Project (#1091 Decisions 9 and 34).
private struct ProjectDialogs: ViewModifier {
    let app: AppModel
    @Binding var draft: String

    private var navigator: Navigator { app.navigator }

    /// The Project Delete Project… asks about, while it is there, and what
    /// it asks about, so what its counts show is what is deleted.
    private var deleting: ProjectQuestion? {
        guard case .deleteProject(let id, let asked, let round) = navigator.presentation,
              let project = app.library.project(id) else { return nil }
        return ProjectQuestion(project: project, asked: asked, round: round)
    }

    /// The question's alerts, which take turns each time the Project changed
    /// before the answer: one just answered can't show again, and its own
    /// dismissal would take a question it matched.
    private func isDeleting(turn: Int) -> Binding<Bool> {
        navigator.isPresenting { if case .deleteProject(_, _, let round) = $0 { round % 2 == turn } else { false } }
    }

    func body(content: Content) -> some View {
        let deleting = deleting
        content
            .alert("New Project", isPresented: navigator.isPresenting { if case .newProject = $0 { true } else { false } }) {
                TextField("Name", text: $draft)
                    .accessibilityIdentifier("new-project-name")
                Button("Cancel", role: .cancel) {}
                Button("Create") { app.newProject(named: draft) }
                    // A Project needs a name (#677).
                    .disabled(draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            } message: {
                Text("Documents you add from its page land in it.")
            }
            .onChange(of: navigator.presentation?.id == Presentation.newProject.id) { _, shown in
                if shown { draft = "" }
            }
            .modifier(DeleteQuestion(app: app, question: deleting, isPresented: isDeleting(turn: 0)))
            .modifier(DeleteQuestion(app: app, question: deleting, isPresented: isDeleting(turn: 1)))
    }
}

/// Delete Project's question: its answer carries what it showed.
private struct ProjectQuestion {
    let project: ProjectSummary
    let asked: ProjectContents
    let round: Int

    var count: Int { asked.documents.count }
    /// While one doesn't open, none can move to Unfiled.
    var canMove: Bool { count > 0 && asked.unreadable.isEmpty }

    /// What comes before the question's words when it asks again.
    var lead: String {
        guard round > 0 else { return "" }
        return String(
            localized: "The Project's documents or AI replies changed before it was deleted, so nothing was deleted. Choose again for them as they are now.")
            + "\n\n"
    }

    var documents: String {
        guard asked.unreadable.isEmpty else {
            let titles = asked.unreadable.map { "“\($0.title)”" }.formatted(.list(type: .and))
            return String(localized: "mdoc can't open \(titles). While that is so, the Project's documents can't move to Unfiled, only be deleted with it.")
        }
        return count == 1
            ? String(localized: "Its document can move to Unfiled, or be deleted with it.")
            : String(localized: "Its \(count) documents can move to Unfiled, or be deleted with it.")
    }

    /// " 2 saved AI replies will be permanently deleted…", as desktop says.
    var replies: String {
        let n = asked.replies.count
        guard n > 0 else { return "" }
        let words = switch (n, count) {
        case (1, 0): String(localized: "1 saved AI reply will be permanently deleted.")
        case (_, 0): String(localized: "\(n) saved AI replies will be permanently deleted.")
        case (1, 1): String(localized: "1 saved AI reply will be permanently deleted, even if you move the document to Unfiled.")
        case (_, 1): String(localized: "\(n) saved AI replies will be permanently deleted, even if you move the document to Unfiled.")
        case (1, _): String(localized: "1 saved AI reply will be permanently deleted, even if you move the documents to Unfiled.")
        case (_, _): String(localized: "\(n) saved AI replies will be permanently deleted, even if you move the documents to Unfiled.")
        }
        return " " + words
    }
}

/// "Delete “Smith v Jones”?": what becomes of its documents.
private struct DeleteQuestion: ViewModifier {
    let app: AppModel
    let question: ProjectQuestion?
    let isPresented: Binding<Bool>

    private func answer(_ question: ProjectQuestion, _ documents: ProjectDeletion) {
        app.deleteProject(question.project.id, documents: documents, asked: question.asked, round: question.round)
    }

    func body(content: Content) -> some View {
        content
            // A Project with documents: move them to Unfiled or delete
            // them; its own AI replies go either way (the maintainer's
            // answer on #1091).
            .alert(
                Text("Delete “\(question?.project.name ?? "")”?"),
                isPresented: question.map { $0.count > 0 } == true ? isPresented : .constant(false),
                presenting: question
            ) { question in
                if question.canMove {
                    Button("Move its documents to Unfiled") { answer(question, .moveToUnfiled) }
                }
                ForEach(question.asked.unreadable) { document in
                    Button("Show “\(document.title)”") { app.navigator.present(.damaged(document)) }
                }
                Button("Delete them", role: .destructive) { answer(question, .deleteDocuments) }
                Button("Cancel", role: .cancel) {}
            } message: { question in
                Text(verbatim: question.lead + question.documents + question.replies)
            }
            // An empty Project asks plainly, as desktop does.
            .alert(
                "Delete Project?",
                isPresented: question.map { $0.count == 0 } == true ? isPresented : .constant(false),
                presenting: question
            ) { question in
                Button("Delete", role: .destructive) { answer(question, .deleteDocuments) }
                Button("Cancel", role: .cancel) {}
            } message: { question in
                Text(verbatim: question.lead + String(
                    localized: "“\(question.project.name)” has no documents. Its names are deleted with it.")
                    + question.replies)
            }
    }
}

/// Settings and the sheets that carry a value: All projects…, Share
/// and the import sheet.
private struct Sheets: ViewModifier {
    let app: AppModel

    private var navigator: Navigator { app.navigator }
    private var library: LibraryModel { app.library }

    /// A sheet that carries a value.
    private enum Sheet: Identifiable {
        case chooseProject(DocumentID), share(ShareItems), importing(PendingImport)

        init?(_ presentation: Presentation) {
            switch presentation {
            case .chooseProject(let id): self = .chooseProject(id)
            case .share(let items): self = .share(items)
            case .importing(let pending): self = .importing(pending)
            default: return nil
            }
        }

        var id: String {
            switch self {
            case .chooseProject(let id): Presentation.chooseProject(id).id
            case .share(let items): Presentation.share(items).id
            case .importing(let pending): Presentation.importing(pending).id
            }
        }
    }

    func body(content: Content) -> some View {
        content
            .sheet(isPresented: navigator.isPresenting { if case .settings = $0 { true } else { false } }) {
                SettingsView(setup: app.setup, preferences: app.preferences) {
                    app.trySample()
                }
            }
            // A reply saved through Restore with mdoc from a share sheet
            // shows once it closes.
            .sheet(item: navigator.presented(Sheet.init), onDismiss: { app.takeInChanges() }) { sheet in
                switch sheet {
                case .chooseProject(let id):
                    ProjectPicker(projects: library.projects.filter { $0.id != library.document(id)?.projectID }) { projectID in
                        navigator.dismiss()
                        app.move(id, to: .existing(projectID))
                    }
                case .share(let items):
                    ActivityView(items: items.items)
                case .importing(let pending):
                    ImportSheet(pending: pending, projects: library.projects, startingProject: pending.project) { title, project in
                        app.finishImport(pending, title: title, into: project)
                    }
                }
            }
    }
}

extension Navigator {
    /// True while what is presented matches; false dismisses it.
    func isPresenting(_ match: @escaping (Presentation) -> Bool) -> Binding<Bool> {
        Binding(
            get: { self.presentation.map(match) ?? false },
            set: { shown in
                if !shown, let current = self.presentation, match(current) { self.dismiss(current.id) }
            })
    }

    /// The value `extract` finds in what is presented; nil dismisses it.
    func presented<Value>(_ extract: @escaping (Presentation) -> Value?) -> Binding<Value?> {
        Binding(
            get: { self.presentation.flatMap(extract) },
            set: { value in
                if value == nil, let current = self.presentation, extract(current) != nil { self.dismiss(current.id) }
            })
    }
}
