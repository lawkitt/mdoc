import UIKit
import XCTest
@testable import mdoc

/// The app shell (ADR 0104): Delete with Undo, and the toast that keeps
/// Undo's time.
@MainActor
final class AppShellTests: XCTestCase {
    private var seeded: Seeded!

    private func app() throws -> AppModel {
        seeded = try Fixture.seeded()
        return Fixture.app(seeded)
    }

    // MARK: Toasts

    /// A toast with an Undo keeps its time: one that would replace it
    /// waits until it ends, then shows on a clock of its own (review of
    /// #1578, round 2, findings 1 and 2).
    func testAToastWaitsBehindAnUndoToast() throws {
        let app = try app()
        let undoable = ToastMessage(text: "Deleted", actionTitle: "Undo", action: {})
        app.show(undoable)
        app.say("Saved elsewhere")
        XCTAssertEqual(app.toast?.id, undoable.id, "the Undo keeps its time")
        let ended = Date.now
        app.toastEnded(undoable.id)
        let said = try XCTUnwrap(app.toast)
        XCTAssertEqual(said.text, "Saved elsewhere")
        XCTAssertGreaterThanOrEqual(said.created, ended)
        app.toastEnded(said.id)
        XCTAssertNil(app.toast)
    }

    // MARK: A move's question

    /// A file opened in mdoc while a move's question is up waits for its
    /// answer: the question is not lost, nor the move with it.
    func testAFileOpenedDuringAMoveSQuestionWaitsForItsAnswer() throws {
        let app = try app()
        let question = MoveQuestion(
            names: [ForgottenName(id: "ann", text: "Ann Lee")], place: "Lease",
            next: .move(seeded.letter, .newProject(name: "Lease")))
        app.navigator.present(.moveForgotten(question))
        app.offer(PendingImport(source: .newDocument, suggestedTitle: "Scan"))
        app.navigator.dismiss()
        guard case .moveForgotten = app.navigator.presentation else {
            return XCTFail("the question went")
        }
        app.navigator.dismiss(Presentation.moveForgotten(question).id)
        guard case .importing = app.navigator.presentation else {
            return XCTFail("the file went")
        }
    }

    // MARK: Delete with Undo (Q17)

    /// Delete hides the document at once, closes it if open, and offers
    /// Undo; Undo puts it back in place, open again.
    func testDeleteOffersUndoThatRestoresInPlace() throws {
        let app = try app()
        let order = app.library.documents.map(\.id)
        app.open(seeded.letter)
        app.delete(seeded.letter)
        XCTAssertFalse(app.library.documents.contains { $0.id == seeded.letter })
        XCTAssertEqual(app.navigator.destination, .start)
        let toast = try XCTUnwrap(app.toast)
        XCTAssertTrue(toast.text.contains(Letters.letterTitle))
        Toast(message: toast) { app.toastEnded(toast.id) }.perform()
        XCTAssertEqual(app.library.documents.map(\.id), order, "back in place")
        XCTAssertEqual(app.navigator.openDocument, seeded.letter, "open again")
        XCTAssertNoThrow(try seeded.library.session(for: seeded.letter))
        XCTAssertNil(app.toast)
    }

    /// The document is deleted when its toast ends.
    func testDeleteHappensWhenTheToastEnds() throws {
        let app = try app()
        app.delete(seeded.letter)
        XCTAssertTrue(seeded.library.snapshot().documents.contains { $0.id == seeded.letter }, "not yet")
        app.toastEnded(try XCTUnwrap(app.toast).id)
        XCTAssertFalse(seeded.library.snapshot().documents.contains { $0.id == seeded.letter })
        XCTAssertFalse(app.library.documents.contains { $0.id == seeded.letter })
        XCTAssertNil(app.toast)
    }

    /// Leaving the foreground deletes it at once, as does another toast
    /// taking the place of Delete's.
    func testDeleteHappensWhenMdocLeavesOrAnotherToastShows() throws {
        let app = try app()
        app.delete(seeded.letter)
        app.leftForeground()
        XCTAssertFalse(seeded.library.snapshot().documents.contains { $0.id == seeded.letter })
        app.delete(seeded.quotation)
        app.show(ToastMessage(text: "Copied"))
        XCTAssertFalse(seeded.library.snapshot().documents.contains { $0.id == seeded.quotation })
        app.undoDelete()
        XCTAssertFalse(app.library.documents.contains { $0.id == seeded.quotation }, "too late for Undo")
    }

    /// A job on the document stops when the delete happens: a scan that
    /// finished later would save the document again.
    func testDeleteStopsTheDocumentsJob() async throws {
        let app = try app()
        let slow = SlowJobs(try seeded.session(seeded.letter), seconds: 30)
        let job = Task { await app.jobs.run(.scan, documentID: seeded.letter, title: "Find names") { try slow.scan(observer: $0) } }
        while app.jobs.current == nil { await Task.yield() }
        app.delete(seeded.letter)
        XCTAssertNotNil(app.jobs.current, "Undo is still offered: the job runs on")
        app.toastEnded(try XCTUnwrap(app.toast).id)
        guard case .cancelled(.user) = await job.value else { return XCTFail("the job was not stopped") }
        XCTAssertNil(app.jobs.current)
        XCTAssertFalse(app.library.documents.contains { $0.id == seeded.letter })
    }
}
