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

    // MARK: A first save that failed (#2040)

    /// A text imported into Harbour whose first save fails, typed into: no
    /// document can be made until `makeDocumentsWritable`.
    private func importedUnsaved() throws -> RealSession {
        library.savePause = .milliseconds(50)
        library.typingPause = .milliseconds(50)
        let session = try XCTUnwrap(
            try library.importDocument(.text("Write to Ann Lee."), title: "Note", into: seeded.harbour) as? RealSession)
        try Fixture.setFolder(seeded.storage.vault.appendingPathComponent("docs"), writable: false)
        XCTAssertThrowsError(try session.recognize(observer: TestObserver()))
        _ = try session.type(SourceRange(start: 0, end: 0), "Dear reader. ")
        return session
    }

    /// The save after typing tries it again and says so while it fails, and
    /// nothing leaves meanwhile; then it lands once, in its Project.
    func testAFailedFirstSaveIsTriedAgain() throws {
        let failed = expectation(description: "told")
        failed.assertForOverFulfill = false
        library.observeSaves { if case .failed = $0 { failed.fulfill() } }
        let session = try importedUnsaved()
        wait(for: [failed], timeout: 10)
        XCTAssertThrowsError(try session.saveChanges())
        XCTAssertNil(session.vaultID)
        XCTAssertThrowsError(try session.copyForAI()) { error in
            guard case CoreError.handOffRefused(.failed) = error else { return XCTFail("\(error)") }
        }
        try makeDocumentsWritable()
        try session.saveChanges()
        let vaultID = try XCTUnwrap(session.vaultID)
        XCTAssertEqual(try Fixture.savedText(vaultID, in: library), "Dear reader. Write to Ann Lee.")
        let rows = library.snapshot().documents.filter { $0.title == "Note" }
        XCTAssertEqual(rows.map(\.id), [session.id])
        XCTAssertEqual(rows.first?.projectID, seeded.harbour)
    }

    /// The open document's Original pane reads the Vault's original once
    /// the retry took the received file.
    func testARetriedFirstSaveKeepsTheOriginalInView() throws {
        library.savePause = .seconds(60)
        library.typingPause = .seconds(60)
        let session = try library.importDocument(
            .file(Fixture.copy("tests/fixtures/pdf-source/comments.pdf", into: seeded.storage), .pdf),
            title: "Contract", into: nil)
        try makeDocumentsUnwritable()
        XCTAssertThrowsError(try session.recognize(observer: TestObserver()))
        try makeDocumentsWritable()
        let app = Fixture.app(seeded)
        app.open(session.id)
        let model = try XCTUnwrap(app.openModel)
        XCTAssertTrue(model.snapshot.original.isReceived)
        try session.setNotes("Call back.")
        app.saveChanges()
        let stored = XCTNSPredicateExpectation(
            predicate: NSPredicate { _, _ in MainActor.assumeIsolated { !model.snapshot.original.isReceived } },
            object: nil)
        wait(for: [stored], timeout: 10)
        guard case .pdf(let bytes) = model.snapshot.original else { return XCTFail("no original") }
        XCTAssertNoThrow(try bytes.data())
    }

    /// Its Project deleted before the next try: refused while it can't be
    /// saved; then it is saved, and moves to Unfiled with the Project's
    /// other documents.
    func testAFailedFirstSaveOutlivesItsProject() throws {
        let session = try importedUnsaved()
        XCTAssertThrowsError(try library.deleteProject(seeded.harbour, documents: .moveToUnfiled))
        XCTAssertTrue(library.vault.projects().contains { $0.id == seeded.harbour.rawValue })
        try makeDocumentsWritable()
        library.typingPause = .seconds(60)
        try library.deleteProject(seeded.harbour, documents: .moveToUnfiled)
        _ = try session.type(SourceRange(start: 0, end: 0), "Now. ")
        try session.saveChanges()
        let vaultID = try XCTUnwrap(session.vaultID)
        XCTAssertEqual(try Fixture.savedText(vaultID, in: library), "Now. Dear reader. Write to Ann Lee.")
        XCTAssertNil(session.snapshot().projectID)
    }

    /// Deleted with its Project before the next try, beside a document with
    /// typing not saved yet: neither comes back by a later save, and
    /// nothing of them is left (#2041).
    func testDeletingAProjectLeavesNothingUnsavedBehind() throws {
        let session = try importedUnsaved()
        library.typingPause = .seconds(60)
        let app = Fixture.app(seeded)
        app.open(seeded.letter)
        let letter = try seeded.session(seeded.letter)
        _ = try letter.type(SourceRange(start: 0, end: 0), "Typed. ")
        try makeDocumentsWritable()
        for project in [seeded.harbour, seeded.ellison] {
            app.askToDeleteProject(project)
            app.deleteProject(project, documents: .deleteDocuments)
            XCTAssertNil(app.library.project(project))
            XCTAssertNil(app.navigator.presentation)
        }
        try? session.saveChanges()
        try? letter.saveChanges()
        app.saveChanges()
        XCTAssertEqual(try library.saveDeferred(), [])
        XCTAssertEqual(library.vault.documents().map(\.id), [], "nothing saved again")
        XCTAssertEqual(PendingImports(storage: seeded.storage).all().map(\.id), [])
        let relaunched = try RealCore.make(
            storage: seeded.storage, keys: FixedVaultKeyStore(), physicalMemory: Fixture.belowFloor)
        XCTAssertTrue(relaunched.library.snapshot().documents.isEmpty)
        XCTAssertTrue(relaunched.library.snapshot().projects.isEmpty)
    }

    /// Its Project unreadable at the first try, and joined at the next: the
    /// open document shows the alias the Project knows the person by.
    func testALateJoinShowsOnTheOpenDocument() throws {
        library.savePause = .seconds(60)
        let other = try library.importDocument(.text("Ann Lee."), title: "Other", into: seeded.harbour)
        _ = try other.recognize(observer: TestObserver())
        _ = try other.propose([.init(wording: "Ann Lee", category: .person)])
        let known = try other.replaceAllPending().markdown
        try other.saveChanges()
        let session = try library.importDocument(.text("Ann Lee."), title: "Note", into: seeded.harbour)
        let projects = seeded.storage.vault.appendingPathComponent("projects").path
        let files = FileManager.default
        try files.setAttributes([.posixPermissions: 0o000], ofItemAtPath: projects)
        defer { try? files.setAttributes([.posixPermissions: 0o700], ofItemAtPath: projects) }
        XCTAssertThrowsError(try session.recognize(observer: TestObserver()))
        let app = Fixture.app(seeded)
        app.open(session.id)
        let model = try XCTUnwrap(app.openModel)
        model.perform { try session.markSelection(SourceRange(start: 0, end: 7), as: .person) }
        model.replaceAllPending()
        XCTAssertNotEqual(model.snapshot.markdown, known, "an alias of its own until it joins")
        try files.setAttributes([.posixPermissions: 0o700], ofItemAtPath: projects)
        app.saveChanges()
        let shown = XCTNSPredicateExpectation(
            predicate: NSPredicate { _, _ in MainActor.assumeIsolated { model.snapshot.markdown == known } }, object: nil)
        wait(for: [shown], timeout: 10)
        XCTAssertEqual(session.snapshot().markdown, known)
    }

    /// A file whose first save makes its record, then finds no storage for
    /// its text. Twice as long in its record, where each quote is escaped,
    /// as in the original: a file size limit between the two is the full
    /// disk.
    private func halfMade() throws -> RealSession {
        let file = seeded.storage.url(.intake).appendingPathComponent("Half.txt")
        try String(repeating: "\"", count: 200_000).write(to: file, atomically: true, encoding: .utf8)
        let session = try XCTUnwrap(
            try library.importDocument(.file(file, .text), title: "Half", into: nil) as? RealSession)
        var limit = rlimit()
        getrlimit(RLIMIT_FSIZE, &limit)
        let ignored = signal(SIGXFSZ, SIG_IGN)
        defer { signal(SIGXFSZ, ignored) }
        var full = limit
        full.rlim_cur = 300_000
        setrlimit(RLIMIT_FSIZE, &full)
        let refused = Result { try session.recognize(observer: TestObserver()) }
        setrlimit(RLIMIT_FSIZE, &limit)
        XCTAssertThrowsError(try refused.get())
        XCTAssertNotNil(session.vaultID, "made, its text not written")
        return session
    }

    /// The lists show a half-made document once, and Delete removes its
    /// record and its original.
    func testDeletingADocumentItsFirstSaveHalfMadeRemovesItsRecord() throws {
        let session = try halfMade()
        let vaultID = try XCTUnwrap(session.vaultID)
        XCTAssertNotNil(try library.vault.original(id: vaultID))
        let title = session.snapshot().title
        XCTAssertEqual(library.snapshot().documents.filter { $0.title == title }.map(\.id), [session.id])

        try library.deleteDocument(session.id)
        XCTAssertFalse(library.snapshot().documents.contains { $0.title == title })
        XCTAssertThrowsError(try library.vault.document(id: vaultID))
        let folder = seeded.storage.vault.appendingPathComponent("docs/\(vaultID)")
        XCTAssertFalse(FileManager.default.fileExists(atPath: folder.path), "its original is gone")
    }

    /// Lining a half-made document up on a locked phone never opens its
    /// empty record over the text. Once it saves, its received files go: the
    /// next launch lists it once.
    func testAHalfMadeDocumentKeepsItsTextAndLandsOnce() throws {
        let session = try halfMade()
        let (title, text) = (session.snapshot().title, session.snapshot().markdown)
        try makeDocumentsUnwritable()
        ProtectedData.isAvailable = false
        XCTAssertEqual(try session.lineUpWithProject().markdown, text)
        ProtectedData.isAvailable = true
        try makeDocumentsWritable()
        try session.saveChanges()
        let relaunched = try RealCore.make(
            storage: seeded.storage, keys: FixedVaultKeyStore(), physicalMemory: Fixture.belowFloor).library
        let rows = relaunched.snapshot().documents.filter { $0.title == title }
        XCTAssertEqual(rows.map(\.id.rawValue), [session.vaultID])
        XCTAssertEqual(try Fixture.savedText(XCTUnwrap(session.vaultID), in: library), text)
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
