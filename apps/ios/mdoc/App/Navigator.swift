import Foundation
import Observation

/// The sidebar's section rows: each opens a page in the main area. All
/// Projects, Unfiled and All Documents (#1091 Decision 33).
enum SidebarSection: String, Hashable, CaseIterable, Identifiable {
    case projects, unfiled, documents
    var id: String { rawValue }
}

/// The ways in that present something: the camera, Photos and Files.
enum Intake: String, Identifiable, Hashable {
    case scan, photos, files
    var id: String { rawValue }
}

/// What the main area shows (ADR 0102): Home (`start`), a sidebar
/// section's page, a Project's page, or a document.
enum Destination: Hashable {
    case start
    case section(SidebarSection)
    case project(ProjectID)
    case document(DocumentID)
}

/// The one thing presented over the screens, from one place in the view
/// tree (`Presenter`): a dialog, a sheet, an add flow or an error.
enum Presentation: Identifiable {
    /// Rename…: the document's new title.
    case renameDocument(DocumentID)
    /// Rename… on a Project's page: its new name.
    case renameProject(ProjectID)
    /// New Project: its name.
    case newProject
    /// Delete Project…: what becomes of its documents (#1091 Decision 9).
    /// `again`: it held something else than its question named (#2041).
    case deleteProject(ProjectID, asked: ProjectContents, round: Int)
    /// An import of a file already in mdoc: Open Existing or Import Again
    /// (#1091 Decision 7).
    case repeatedImport(RepeatedImport)
    /// Move to Project › New Project…: a name for the Project the document moves to.
    case moveToNewProject(DocumentID)
    /// Move to Project › All Projects…: every other Project, to move the document to.
    case chooseProject(DocumentID)
    /// A move to a Project that forgot names the document restores: Move or
    /// Cancel.
    case moveForgotten(MoveQuestion)
    /// Share from a document's menu: the reviewed text.
    case share(ShareItems)
    case settings
    /// An add flow from Start, the sidebar's New menu or the Documents page.
    case intake(Intake)
    /// Something brought in, waiting for its title and Project.
    case importing(PendingImport)
    /// Try a sample on an edited sample: "Restore the sample?"
    case restoreSample(DocumentID)
    /// Copy for AI or Share refused a document from a menu: why, with the
    /// step that resolves it, never the core's words (#1209).
    case refusal(DocumentID, HandOffRefusal)
    /// Something went wrong.
    case error(String)

    var id: String {
        switch self {
        case .renameDocument(let id): "rename-\(id.rawValue)"
        case .renameProject(let id): "rename-project-\(id.rawValue)"
        case .newProject: "new-project"
        case .deleteProject(let id, _, let round): "delete-project-\(id.rawValue)-\(round)"
        case .repeatedImport(let repeated): "repeated-import-\(repeated.id)"
        case .moveToNewProject(let id): "new-project-\(id.rawValue)"
        case .chooseProject(let id): "choose-project-\(id.rawValue)"
        case .moveForgotten(let question): "move-forgotten-\(question.id)"
        case .share(let items): "share-\(items.id)"
        case .settings: "settings"
        case .intake(let intake): "intake-\(intake.rawValue)"
        case .importing(let pending): "import-\(pending.id)"
        case .restoreSample(let id): "restore-sample-\(id.rawValue)"
        case .refusal(let id, _): "refusal-\(id.rawValue)"
        case .error(let message): "error-\(message)"
        }
    }
}

/// Names the user forgot in Project `place`, asked about before a document
/// that restores them goes there.
struct MoveQuestion {
    enum Next {
        case move(DocumentID, ProjectChoice)
        case undo(ProjectMove)
    }

    let id = UUID()
    var names: [ForgottenName]
    var place: String
    var next: Next

    /// Their words, each once: two people may have the same ones.
    private var words: [String] {
        names.map(\.text).reduce(into: []) { if !$0.contains($1) { $0.append($1) } }
    }

    var title: String {
        let names = words.formatted(.list(type: .and))
        return String(localized: "You forgot \(names) in “\(place)”.")
    }

    var detail: String {
        words.count == 1
            ? String(localized: "If you move this document there, mdoc can't restore the name in it or in its replies. You can move the document back to restore it.")
            : String(localized: "If you move this document there, mdoc can't restore these names in it or in its replies. You can move the document back to restore them.")
    }
}

/// One owner of where the app is (ADR 0104): what the main area shows,
/// whether the sidebar shows, and the one thing presented over it. Every
/// layout reads the same values; nothing else writes them.
@MainActor
@Observable
final class Navigator {
    private(set) var destination: Destination = .start
    /// The sidebar shows: the drawer is open (iPhone, a narrow iPad), or the
    /// standing column is (a wide iPad). The drawer's drag and the split
    /// view's own button set it too.
    var showsSidebar = false
    /// The sidebar is a standing column, not a drawer: the window is wide
    /// (`DocumentLayout`). The root says when that changes.
    private(set) var sidebarStands = false
    private(set) var presentation: Presentation?
    /// What came while a move's question was up, a file opened in mdoc: each
    /// shows once the question is answered.
    private var waiting: [Presentation] = []
    /// ⌘K's request until the sidebar takes it, focusing its search (#675).
    private(set) var searchPending = false

    /// The open document; nil shows Start or a section's page.
    var openDocument: DocumentID? {
        if case .document(let id) = destination { id } else { nil }
    }

    /// The section whose page shows, if one does.
    var section: SidebarSection? {
        if case .section(let section) = destination { section } else { nil }
    }

    /// The Project whose page shows, if one does.
    var project: ProjectID? {
        if case .project(let id) = destination { id } else { nil }
    }

    /// Shows `destination` in the main area, closing the drawer and
    /// Settings over it.
    func show(_ destination: Destination) {
        self.destination = destination
        if case .settings = presentation { presentation = nil }
        if !sidebarStands { showsSidebar = false }
    }

    /// The window turned wide or narrow: a standing column shows, and a
    /// drawer starts closed, so a window that narrows opens nothing over
    /// the screen.
    func sidebarLayoutChanged(stands: Bool) {
        sidebarStands = stands
        showsSidebar = stands
    }

    /// ⌘K: the sidebar shows with its search focused.
    func requestSearch() {
        showsSidebar = true
        searchPending = true
    }

    /// Whether ⌘K asked for the search and no sidebar took it yet; taking it
    /// clears it.
    func takeSearchRequest() -> Bool {
        defer { searchPending = false }
        return searchPending
    }

    /// Shows `presentation` in place of what is presented; a move's question
    /// stays until it is answered, and `presentation` waits for it.
    func present(_ presentation: Presentation) {
        if case .moveForgotten = self.presentation {
            waiting.append(presentation)
        } else {
            self.presentation = presentation
        }
    }

    /// Dismisses what is presented, if it is still `id` (a newer
    /// presentation stays); a move's question only by its own id.
    func dismiss(_ id: Presentation.ID? = nil) {
        guard let current = presentation, id == nil || current.id == id else { return }
        if case .moveForgotten = current, id == nil { return }
        presentation = waiting.isEmpty ? nil : waiting.removeFirst()
    }
}
