import AppIntents
import Foundation

/// Pseudonymize text and Restore text as Shortcuts actions (#1164 decision
/// 11, Milestone 2 item 19, the maintainer's answers of 2026-11-25). Only
/// behind Settings › AI connector (preview): while it is off each action
/// refuses, and no App Shortcut offers them.
///
/// - Pseudonymize text saves the text as a new document in a Project, or
///   in Unfiled, and opens it in mdoc for review. It returns no text: the
///   document it made is not reviewed yet, and no action hides names
///   without review.
/// - Restore text restores an AI reply with a Project's names, or, once the
///   user confirms it, with the one Project whose Copy for AI carried its
///   aliases (#1781, #2032). It saves nothing; the restored text goes
///   wherever the shortcut sends it.
enum ShortcutActions {
    /// Refused while Settings › AI connector (preview) is off.
    static func checkPreview(_ preferences: Preferences) throws {
        guard preferences.aiConnectorPreview else { throw ShortcutFailure.previewOff }
    }

    /// Restore text: `reply` restored with `project`'s names, or, with no
    /// Project, with the one Project whose copies for AI carried its
    /// aliases, once `confirm` returns from asking the user the question it
    /// is given (#2032); with none or several, it asks for a Project
    /// (#1781). The core restores nothing before that, then restores with
    /// the Project asked about, by its id, or refuses: it never guesses
    /// again. An Unfiled document is refused, not asked about: its title
    /// can hold names as written. Nothing is saved.
    @MainActor
    static func restore(
        _ reply: String, project: ProjectID?, store: any ReplyStore,
        preferences: Preferences, confirm: (String) async throws -> Void
    ) async throws -> String {
        try checkPreview(preferences)
        guard !reply.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { throw ShortcutFailure.noReply }
        if let project {
            return try restore(reply, with: project, store: store)
        }
        let places = store.places()
        // Where it came from could not be read, or not to one place: no
        // place is offered.
        guard let place = (try? store.sentFrom(reply)).flatMap(places.only) else {
            throw ShortcutFailure.chooseProject
        }
        guard case .project(let id) = place, let guessed = places.projects.first(where: { $0.id == id }) else {
            throw ShortcutFailure.fromUnfiled
        }
        do {
            try await confirm(question(guessed, created: places.dates[place] ?? ""))
        } catch {
            // Cancelled, or nobody there to answer.
            throw ShortcutFailure.notConfirmed
        }
        // Turned off while the question was up.
        try checkPreview(preferences)
        return try restore(reply, with: id, store: store)
    }

    private static func restore(_ reply: String, with project: ProjectID, store: any ReplyStore) throws -> String {
        do {
            return try store.restore(reply, with: .project(project)).text
        } catch where !store.places().contains(.project(project)) {
            throw ShortcutFailure.projectGone
        }
    }

    /// What the system asks before a guessed Project restores. Names
    /// repeat, so it says how many documents the Project has and when it
    /// was created.
    private static func question(_ project: RestorePlaces.Project, created: String) -> String {
        String(localized: "Restore with the names of the Project “\(project.name)”? It has \(project.documents) documents and was created \(created).")
    }

    /// The Projects the Project parameter offers, pinned first, then most
    /// recently updated, from a read-only handle on the Vault; none while
    /// the preview is off, or mdoc has no Vault yet or it can't be opened.
    static func suggestedProjects(
        preferences: Preferences, store: () throws -> any ReplyStore
    ) -> [ProjectEntity] {
        guard preferences.aiConnectorPreview else { return [] }
        return ((try? store().places().projects) ?? []).map { ProjectEntity($0.summary) }
    }

    /// The Projects a saved shortcut names, one for each id: as the Vault
    /// has it, or kept by its id under a placeholder name when it is no
    /// longer there, or while the preview is off (the Vault is not read
    /// then). The action then runs and says why it refuses, rather than
    /// running with no Project: Unfiled, or the place its copy went to.
    static func savedProjects(
        _ ids: [String], preferences: Preferences, store: () throws -> any ReplyStore
    ) -> [ProjectEntity] {
        guard preferences.aiConnectorPreview else {
            return ids.map { ProjectEntity(id: $0, name: String(localized: "Project")) }
        }
        let projects = (try? store().places().projects) ?? []
        return ids.map { id in
            projects.first { $0.id.rawValue == id }.map { ProjectEntity($0.summary) }
                ?? ProjectEntity(id: id, name: String(localized: "Project no longer in mdoc"))
        }
    }
}

/// Why a Shortcuts action returned nothing, in words the Shortcuts app
/// shows: it reads `localizedStringResource` only, and says "error 4" for
/// an error with none. None names a document: titles hold names as written.
enum ShortcutFailure: Error, Equatable, LocalizedError, CustomLocalizedStringResourceConvertible {
    case previewOff
    case noText
    case noReply
    case projectGone
    /// Restore text with no Project, and not one place its aliases' copies
    /// went to (#1781).
    case chooseProject
    /// Restore text with no Project, for a reply that seems to come from an
    /// Unfiled document. It suggests no Project: one picked to get past
    /// this could restore someone else (#2032).
    case fromUnfiled
    /// The user did not confirm the guessed Project, or nobody was there.
    case notConfirmed
    /// The new document is open in mdoc, not yet Ready.
    case needsReview
    /// The new document is in mdoc, not read yet: another job held the
    /// one job slot.
    case notReadYet

    var errorDescription: String? { String(localized: localizedStringResource) }

    var localizedStringResource: LocalizedStringResource {
        switch self {
        case .previewOff:
            "Turn on AI connector (preview) in Settings"
        case .noText:
            "There is no text to pseudonymize."
        case .noReply:
            "There is no reply to restore."
        case .projectGone:
            "That Project is no longer in mdoc."
        case .chooseProject:
            "Choose a Project: mdoc can't tell which document or Project this text came from."
        case .fromUnfiled:
            "This text seems to come from an Unfiled document. Share it to Restore with mdoc to see which one."
        case .notConfirmed:
            "Nothing was restored: mdoc needs you to confirm the Project this text seems to come from."
        case .notReadYet:
            "The text is in mdoc as a new document, not read yet while mdoc finishes another job. Open it in mdoc to read and review it."
        case .needsReview:
            "The text is in mdoc for review, open as a new document. Once it is reviewed, Copy for AI gives its text with names replaced."
        }
    }
}

extension AppModel {
    /// Pseudonymize text from Shortcuts: `text` becomes a new document in
    /// `project`, or Unfiled for nil, opens and is read as a paste is, and
    /// waits there for review. Once it is open this throws `needsReview`,
    /// which stops the shortcut: nothing comes back on the run that made
    /// it, even when the Vault would count it Ready (below the name
    /// finder's floor, a document with no names marked by hand is), since
    /// nobody has read it yet and no action hides names without review.
    /// Once reviewed, Copy for AI and Ask AI give its text.
    func addForReview(fromShortcut text: String, into project: ProjectID?) async throws {
        try ShortcutActions.checkPreview(preferences)
        guard let pending = Importer.text(text) else { throw ShortcutFailure.noText }
        if let project, library.project(project) == nil { throw ShortcutFailure.projectGone }
        let session = try library.importDocument(pending, title: pending.suggestedTitle, into: project)
        navigator.dismiss()
        open(session.id)
        guard let model = documents.model(for: session.id) else { throw CoreError.notFound }
        if model.snapshot.phase == nil {
            await model.recognize()
        }
        // Another document's job held the slot: it is in mdoc, unread, and
        // a second run would add it again.
        guard model.snapshot.phase != nil else { throw ShortcutFailure.notReadYet }
        throw ShortcutFailure.needsReview
    }
}
