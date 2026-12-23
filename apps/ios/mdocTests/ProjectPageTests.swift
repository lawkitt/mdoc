import MdocFFI
import XCTest
@testable import mdoc

/// Delete Project's two answers and Unfiled's multi-select delete (#1091
/// Decisions 5 and 9), on the real core: driven through `AppModel` and
/// `LibraryModel` as the screens drive them, and checked by what the lists
/// and the Vault show.
@MainActor
final class ProjectPageTests: XCTestCase {
    private var seeded: Seeded!

    private func app() throws -> AppModel {
        seeded = try Fixture.seeded()
        return Fixture.app(seeded)
    }

    private var vault: MdocFFI.Vault {
        get throws { try XCTUnwrap(seeded.core.library as? RealLibrary).vault }
    }

    /// The error the app presents, if it presents one.
    private func error(_ app: AppModel) -> String? {
        if case .error(let message) = app.navigator.presentation { message } else { nil }
    }

    /// An AI reply saved by the Project itself, as Restore with mdoc saves
    /// one.
    private func projectReply(_ project: ProjectID) throws -> String {
        try vault.saveReply(
            sharedFrom: .project(id: project.rawValue), title: "Reply to the Project", sourceApp: nil,
            markdown: "Noted.").id
    }

    // MARK: Delete Project (#1091 Decision 9)

    /// "Move its documents to Unfiled": they land there with their text and
    /// names, the open one with them (an iPad's sidebar stands beside it);
    /// the Project and its own AI replies go.
    func testDeletingAProjectCanMoveItsDocumentsToUnfiled() throws {
        let app = try app()
        let reply = try projectReply(seeded.ellison)
        app.open(seeded.letter)
        let letter = try XCTUnwrap(app.openModel)
        let text = letter.snapshot.markdown
        app.askToDeleteProject(seeded.ellison)
        guard case .deleteProject(seeded.ellison, _, _) = app.navigator.presentation else {
            return XCTFail("no question: \(String(describing: app.navigator.presentation))")
        }

        app.answerDeleteProject(.moveToUnfiled)
        XCTAssertNil(error(app))
        XCTAssertNil(app.library.project(seeded.ellison))
        XCTAssertEqual(Set(app.library.unfiled.map(\.id)), [seeded.letter, seeded.quotation])
        XCTAssertEqual(app.navigator.openDocument, seeded.letter, "it stays open")
        XCTAssertEqual(app.toast?.text, "Deleted \(Letters.ellisonProject)")
        XCTAssertThrowsError(try vault.reply(id: reply), "the Project's own reply went with it")
        XCTAssertNil(letter.snapshot.projectID, "the open letter shows it in Unfiled")
        XCTAssertEqual(letter.snapshot.markdown, text)
        XCTAssertNotNil(app.library.project(seeded.harbour), "other Projects stay")
    }

    /// "Delete them": the documents go with the Project, the open one
    /// closing first; other Projects keep theirs.
    func testDeletingAProjectCanDeleteItsDocuments() throws {
        let app = try app()
        app.open(seeded.letter)
        app.askToDeleteProject(seeded.ellison)
        app.answerDeleteProject(.deleteDocuments)
        XCTAssertNil(error(app))
        XCTAssertNil(app.library.project(seeded.ellison))
        XCTAssertNil(app.library.document(seeded.letter))
        XCTAssertNil(app.library.document(seeded.quotation))
        XCTAssertEqual(app.navigator.destination, .start, "the open document closed")
        XCTAssertNil(app.documents.model(for: seeded.letter))
        XCTAssertEqual(try vault.documents().count, 0, "the tenancy is not saved yet; nothing else is left")
        XCTAssertEqual(app.library.documents(in: seeded.harbour).map(\.id), [seeded.tenancy])
    }

    /// A reply or a document that came while the question was up: nothing is
    /// deleted, whichever answer, and the question comes again for the
    /// Project as it is now, each time, though the question is gone from the
    /// screen by the time its answer comes (#2041).
    func testDeleteProjectAsksAgainWhenItsContentsChanged() throws {
        for documents in [ProjectDeletion.moveToUnfiled, .deleteDocuments] {
            for reply in [true, false] {
                let app = try app()
                let before = try vault.documents().count
                app.askToDeleteProject(seeded.ellison)
                for _ in 0..<2 {
                    let answered = try XCTUnwrap(app.navigator.presentation)
                    guard case .deleteProject(let id, let asked, let round) = answered else { return XCTFail("no question") }
                    if reply {
                        _ = try projectReply(seeded.ellison)
                    } else {
                        _ = try seeded.library.importDocument(.text("Ann Lee"), title: "Late", into: seeded.ellison)
                    }
                    app.navigator.dismiss()
                    app.deleteProject(id, documents: documents, asked: asked, round: round)
                    XCTAssertNotNil(app.library.project(seeded.ellison), "\(documents), reply \(reply)")
                    XCTAssertEqual(try vault.documents().filter { $0.projectId == seeded.ellison.rawValue }.count, before)
                    XCTAssertNotEqual(try XCTUnwrap(app.navigator.presentation, "it asks again").id, answered.id)
                }

                app.answerDeleteProject(documents)
                XCTAssertNil(app.library.project(seeded.ellison))
                XCTAssertNil(app.navigator.presentation)
                XCTAssertTrue(app.library.documents(in: seeded.ellison).isEmpty)
            }
        }
    }

    /// An import not read yet that was to join the deleted Project lands in
    /// Unfiled once it is read; with "Delete them" it goes too.
    func testAnImportNotReadYetFollowsItsProject() throws {
        let app = try app()
        let moved = try seeded.library.importDocument(.text(Letters.quotation), title: "Second quotation", into: seeded.ellison)
        // The lists don't show it yet: the question takes it in first.
        app.askToDeleteProject(seeded.ellison)
        app.answerDeleteProject(.moveToUnfiled)
        _ = try moved.recognize(observer: TestObserver())
        app.library.refresh()
        let row = try XCTUnwrap(app.library.document(moved.id))
        XCTAssertNil(row.projectID)
        XCTAssertNil(error(app))

        let deleted = try seeded.library.importDocument(.text("Ann Lee"), title: "Note", into: seeded.harbour)
        app.askToDeleteProject(seeded.harbour)
        app.answerDeleteProject(.deleteDocuments)
        XCTAssertNil(app.library.document(deleted.id))
        XCTAssertNil(app.library.document(seeded.tenancy))
    }

    // MARK: Unfiled's multi-select delete (#1091 Decision 5)

    /// Documents selected together leave the lists under one toast whose
    /// Undo brings them all back; once it ends, they are deleted, and the
    /// others stay.
    func testUnfiledDeletesSeveralUnderOneUndo() throws {
        let app = try app()
        let ids = try ["One", "Two", "Three"].map { title in
            let session = try seeded.library.importDocument(.text("\(title) Ann Lee"), title: title, into: nil)
            _ = try session.recognize(observer: TestObserver())
            return session.id
        }
        app.library.refresh()
        app.open(.unfiled)
        XCTAssertEqual(Set(app.library.unfiled.map(\.id)), Set(ids))

        app.delete([ids[0], ids[2]])
        XCTAssertEqual(app.library.unfiled.map(\.id), [ids[1]])
        let toast = try XCTUnwrap(app.toast)
        XCTAssertEqual(toast.text, "Deleted 2 documents")
        toast.action?()
        XCTAssertEqual(Set(app.library.unfiled.map(\.id)), Set(ids), "Undo brings both back")

        app.delete([ids[0], ids[2]])
        app.toastEnded(try XCTUnwrap(app.toast).id)
        XCTAssertNil(error(app))
        XCTAssertEqual(app.library.unfiled.map(\.id), [ids[1]])
        XCTAssertEqual(try vault.unfiled().count, 1, "deleted in the Vault")
        XCTAssertEqual(app.library.documents.count, 4, "the Projects' documents stay")
    }
}
