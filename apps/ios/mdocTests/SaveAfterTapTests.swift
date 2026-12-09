import Foundation
import XCTest
@testable import mdoc

/// The save follows the tap (ADR 0104, Calls stay synchronous while they
/// are cheap): a review tap is saved at a flush point (mdoc leaving the
/// foreground, Copy for AI and Share, leaving the document), on unlock, and
/// after a failure; never for a deleted document.
@MainActor
final class SaveAfterTapTests: XCTestCase {
    // Set and cleared around each test, on the main thread.
    nonisolated(unsafe) private var seeded: Seeded!

    override func setUpWithError() throws {
        seeded = try Fixture.seeded()
    }

    override func tearDown() {
        ProtectedData.isAvailable = true
        if let seeded {
            try? Fixture.setVault(seeded.storage, writable: true)
        }
    }

    private var library: RealLibrary { seeded.library as! RealLibrary }

    /// The letter's text as saved in the Vault now.
    private func onDisk() throws -> String {
        let id = try XCTUnwrap((try seeded.session(seeded.letter) as? RealSession)?.vaultID)
        return try Fixture.savedText(id, in: library)
    }

    /// Replace on each of the letter's first `count` proposals, as taps.
    @discardableResult
    private func tapReplace(_ count: Int = 1) throws -> DocumentSnapshot {
        let session = try seeded.session(seeded.letter)
        var snapshot = session.snapshot()
        for _ in 0..<count {
            let next = try XCTUnwrap(snapshot.candidates.first { $0.state == .proposed })
            snapshot = try session.decide(next.id, .replace, scope: .all)
        }
        return snapshot
    }

    private func makeDocumentsUnwritable() throws {
        try Fixture.setVault(seeded.storage, writable: false)
    }

    private func makeDocumentsWritable() throws {
        try Fixture.setVault(seeded.storage, writable: true)
    }

    // MARK: Flush points

    /// Copy for AI and Share save first: the Restore extension reads the
    /// Project from disk.
    func testCopyForAISavesFirst() throws {
        library.savePause = .seconds(60)
        let session = try seeded.session(seeded.letter)
        _ = try session.replaceAllPending()
        _ = try session.copyForAI()
        XCTAssertEqual(try onDisk(), session.snapshot().markdown)
    }

    /// Leaving the document for any other screen saves it.
    func testLeavingADocumentSavesIt() throws {
        library.savePause = .seconds(60)
        let app = Fixture.app(seeded)
        app.open(seeded.letter)
        let tapped = try tapReplace()
        XCTAssertNotEqual(try onDisk(), tapped.markdown)
        app.open(.documents)
        XCTAssertEqual(try onDisk(), tapped.markdown)
    }

    /// A document opened from disk opens in its Project as saved: a name
    /// another document's taps marked and replaced is saved first, so it is
    /// proposed in the one opened too (after a relaunch, no document has a
    /// session yet).
    func testOpeningADocumentSavesTheOthersFirst() throws {
        let relaunched = try XCTUnwrap(
            try RealCore.make(storage: seeded.storage, keys: FixedVaultKeyStore(), physicalMemory: Fixture.belowFloor)
                .library as? RealLibrary)
        relaunched.savePause = .seconds(60)
        let documents = relaunched.snapshot().documents
        let letterID = try XCTUnwrap(documents.first { $0.title == Letters.letterTitle }?.id)
        let quotationID = try XCTUnwrap(documents.first { $0.title == Letters.quotationTitle }?.id)
        let letter = try relaunched.session(for: letterID)
        let markdown = letter.snapshot().markdown
        let found = try XCTUnwrap(markdown.range(of: "staircase"))
        let byteStart = markdown[..<found.lowerBound].utf8.count
        let marked = try letter.markSelection(SourceRange(start: byteStart, end: byteStart + "staircase".utf8.count))
        let mark = try XCTUnwrap(marked.candidates.first { $0.original == "staircase" && $0.state == .proposed })
        _ = try letter.decide(mark.id, .replace, scope: .all)
        let quotation = try relaunched.session(for: quotationID)
        XCTAssertTrue(quotation.snapshot().candidates.contains { $0.original == "staircase" }, "proposed from the Project")
    }

    /// mdoc leaving the foreground saves every document.
    func testLeavingTheForegroundSaves() throws {
        library.savePause = .seconds(60)
        let app = Fixture.app(seeded)
        app.open(seeded.letter)
        let tapped = try tapReplace()
        app.saveChanges()
        XCTAssertEqual(try onDisk(), tapped.markdown)
        XCTAssertNil(app.navigator.presentation)
    }

    // MARK: Failures

    /// A save after the taps that fails shows on the document as any save
    /// failure does, and the change stays to save.
    func testAFailedSaveShowsOnTheDocument() throws {
        library.savePause = .milliseconds(50)
        let app = Fixture.app(seeded)
        app.open(seeded.letter)
        let model = try XCTUnwrap(app.openModel)
        try makeDocumentsUnwritable()
        let tapped = try tapReplace()
        let shown = XCTNSPredicateExpectation(
            predicate: NSPredicate { _, _ in MainActor.assumeIsolated { model.errorMessage != nil } }, object: nil)
        wait(for: [shown], timeout: 10)
        let message = try XCTUnwrap(model.errorMessage)
        XCTAssertTrue(message.hasPrefix("mdoc could not save this change"), message)
        try makeDocumentsWritable()
        app.saveChanges()
        XCTAssertEqual(try onDisk(), tapped.markdown)
    }

    /// The phone locked before the save: the library's files are
    /// unwritable, so it saves once the phone unlocks, with no error.
    func testATapLeftWhenThePhoneLocksSavesOnUnlock() throws {
        library.savePause = .seconds(60)
        let session = try seeded.session(seeded.letter)
        let tapped = try tapReplace()
        try makeDocumentsUnwritable()
        ProtectedData.isAvailable = false
        XCTAssertNoThrow(try session.saveChanges())
        XCTAssertEqual(try library.saveDeferred(), [], "still locked")
        ProtectedData.isAvailable = true
        try makeDocumentsWritable()
        XCTAssertEqual(try library.saveDeferred(), [seeded.letter])
        XCTAssertEqual(try onDisk(), tapped.markdown)
    }

    /// An import read while the phone was locked waits for its first save,
    /// which joins the Project chosen for it. A save of the taps once mdoc is
    /// back (the scene turns inactive before active) runs that save first,
    /// never one that leaves it Unfiled.
    func testAFlushRunsTheImportsHeldBackSaveFirst() throws {
        library.savePause = .seconds(60)
        let session = try library.importDocument(.text("Write to ann@example.com."), title: "Note", into: seeded.harbour)
        try makeDocumentsUnwritable()
        ProtectedData.isAvailable = false
        _ = try session.recognize(observer: TestObserver())
        try makeDocumentsWritable()
        try session.saveChanges()
        XCTAssertNotNil((session as? RealSession)?.vaultID, "saved")
        XCTAssertEqual(session.snapshot().projectID, seeded.harbour)
        ProtectedData.isAvailable = true
        XCTAssertEqual(try library.saveDeferred(), [], "saved once")
        XCTAssertEqual(library.snapshot().projects.count, 2, "no Project of its own")
        XCTAssertEqual(library.snapshot().documents.first { $0.id == session.id }?.projectID, seeded.harbour)
    }

    /// A deleted document's scheduled save never runs: it neither writes
    /// the file again nor reports a save that failed.
    func testADeletedDocumentIsNotSavedAgain() throws {
        library.savePause = .milliseconds(100)
        // Held, as the document's model holds it while its delete's toast shows.
        let session = try XCTUnwrap(try seeded.session(seeded.letter) as? RealSession)
        let vaultID = try XCTUnwrap(session.vaultID)
        try tapReplace()
        let saved = expectation(description: "no save")
        saved.isInverted = true
        library.observeSaves { _ in saved.fulfill() }
        try library.deleteDocument(seeded.letter)
        wait(for: [saved], timeout: 0.5)
        XCTAssertThrowsError(try library.vault.document(id: vaultID))
        withExtendedLifetime(session) {}
    }
}
