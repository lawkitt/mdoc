import XCTest
@testable import mdoc

/// Slice 6 of ADR 0109 on the real core: a new document left with text,
/// composed text included, stays; Find names again right after Done
/// proposes the typed name.
@MainActor
final class NewDocumentTests: XCTestCase {
    private var seeded: Seeded!

    private func app() throws -> AppModel {
        seeded = try Fixture.seeded()
        return Fixture.app(seeded)
    }

    /// Waits, without a fixed delay, until `condition` holds.
    private func wait(_ what: String, timeout: TimeInterval = 10, until condition: @escaping @MainActor () -> Bool) {
        let met = XCTNSPredicateExpectation(
            predicate: NSPredicate { _, _ in MainActor.assumeIsolated { condition() } }, object: nil)
        met.expectationDescription = what
        wait(for: [met], timeout: timeout)
    }

    /// New document from the + menu: open, in edit mode, in a Project of its
    /// own.
    private func newDocument(_ app: AppModel) throws -> DocumentViewModel {
        app.newDocument()
        let model = try XCTUnwrap(app.openModel)
        wait("edit mode") { model.isEditing }
        return model
    }

    /// `newDocument` from an async test, which must not block the main
    /// actor the import runs on.
    private func newDocument(_ app: AppModel) async throws -> DocumentViewModel {
        app.newDocument()
        let model = try XCTUnwrap(app.openModel)
        let editing = XCTNSPredicateExpectation(
            predicate: NSPredicate { _, _ in MainActor.assumeIsolated { model.isEditing } }, object: nil)
        await fulfillment(of: [editing], timeout: 10)
        return model
    }

    private func type(_ text: String, in model: DocumentViewModel) {
        let end = model.coreText().text.utf8.count
        XCTAssertNotNil(model.typed(SourceRange(start: end, end: end), text, model.coreText().revision))
    }

    // MARK: New document

    /// Text still being composed (IME) when the document is left is text:
    /// it is committed first, and the document stays (review finding 1).
    func testComposedTextIsCommittedBeforeTheEmptyCheck() throws {
        let app = try app()
        let model = try newDocument(app)
        // What the text view's flush does with marked text.
        model.typing.flush = { _ = model.typed(SourceRange(start: 0, end: 0), "日本語", model.coreText().revision) }
        app.showStart()
        XCTAssertEqual(app.library.document(model.id)?.title, "日本語")
    }

    /// A new document with text stays when left, under its first line.
    func testANewDocumentWithTextStays() throws {
        let app = try app()
        let model = try newDocument(app)
        type("Shopping list", in: model)
        app.open(seeded.letter)
        let row = try XCTUnwrap(app.library.documents.first { $0.origin == .new })
        XCTAssertEqual(row.title, "Shopping list", "leaving follows the line too, through the save")
    }

    // MARK: Find names again

    /// Find names again tapped right after Done, while Done's discovery and
    /// edit scan run off the main thread (#1255). Here Done's discovery is
    /// slow, as on a phone: it goes on once the core's scan has begun, or
    /// after half a second. Find names again waits for Done's work, so
    /// Done's edit scan, a newer core job, never stops the scan, which
    /// would end it as failed with the typed name maybe not yet proposed,
    /// and Done's older snapshot never replaces the scan's.
    func testFindNamesAgainRightAfterDoneWaitsForDonesScan() async throws {
        seeded = try Fixture.seeded()
        let session = SlowJobs(try seeded.session(seeded.letter), seconds: 0)
        let started = Signal()
        let editsScanned = Signal()
        session.beforeDiscover = { started.wait(timeout: 0.5) }
        session.afterScanEdits = { editsScanned.raise() }
        // The core's scan, once begun, gives Done's edit scan the time to start.
        session.coreScanStarted = {
            started.raise()
            editsScanned.wait(timeout: 5)
        }
        let letter = DocumentViewModel(
            session: session, jobs: LongJobRunner(background: NoBackgroundContinuation()),
            storage: seeded.storage, findsNames: true)
        letter.enterEditMode()
        type("\n\nCopy to new.person@example.com.", in: letter)
        letter.doneEditing()
        await letter.findNamesAgain()

        XCTAssertNil(letter.errorMessage, "Done's edit scan stopped the scan")
        XCTAssertTrue(letter.notice?.hasSuffix("to review: tap underlined text") ?? false, letter.notice ?? "no notice")
        let typed = { letter.snapshot.candidates.contains { $0.original == "new.person@example.com" && $0.state == .proposed } }
        XCTAssertTrue(typed())
        await letter.doneWork?.value
        XCTAssertTrue(typed(), "Done's snapshot replaced the scan's")
        XCTAssertEqual(letter.snapshot.candidates, session.snapshot().candidates)
    }
}
