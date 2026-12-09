import Foundation
import enum MdocFFI.CoreFailure
import XCTest
@testable import mdoc

/// The app over the core (ADR 0104): a cancel stops only its own job, the
/// library reads a session while its job runs, a name is found however its
/// accent is written, and a document not opened this run deletes.
final class CoreWiringTests: XCTestCase {
    private var storage: MdocStorage!
    /// The cores a test opened, whose scheduled saves go before its storage.
    private var cores: [Core] = []

    override func setUpWithError() throws {
        storage = try Fixture.temporaryStorage()
        cores = []
    }

    /// A decision schedules a save (`SaveScheduler.pause`): saved now, it
    /// can't fire after the storage is gone and recreate the Vault lock in
    /// the temporary folder while a later test watches that folder.
    override func tearDown() {
        for core in cores {
            try? core.library.saveChanges()
        }
        cores = []
        try? FileManager.default.removeItem(at: storage.root)
    }

    private func core() throws -> Core {
        let core = try RealCore.make(storage: storage, keys: FixedVaultKeyStore(), physicalMemory: Fixture.belowFloor)
        cores.append(core)
        return core
    }

    private static let letter = """
        # Letter

        Please reply to maya.ellison@example.com or call 01632 960 418.
        Ms Ellison's account: GB82 WEST 1234 5698 7654 32.
        """

    /// Read, not scanned yet.
    private func imported(_ core: Core, text: String = letter) throws -> any DocumentSession {
        let session = try core.library.importDocument(.text(text), title: "Letter", into: nil)
        _ = try session.recognize(observer: TestObserver())
        return session
    }

    // MARK: #680, cancel by job

    /// A cancel that comes before the core starts the job (the user's tap,
    /// or the background time running out, just as it starts) stops it.
    func testACancelJustBeforeAJobStartsStopsIt() throws {
        let session = try imported(core())
        let observer = TestObserver()
        observer.cancel()
        XCTAssertThrowsError(try session.scan(observer: observer)) { error in
            XCTAssertEqual(error as? CoreError, .cancelled)
        }
        XCTAssertEqual(session.snapshot().phase, .unscanned)
        // The cancel was that job's: the next one runs.
        XCTAssertEqual(try session.scan(observer: TestObserver()).phase, .reviewing)
    }

    /// A cancel of a job that ended (its background time running out after
    /// it finished) never stops the job that runs next.
    func testACancelAfterAJobEndedNeverStopsTheNext() throws {
        let session = try imported(core())
        let first = TestObserver()
        _ = try session.scan(observer: first)
        let second = TestObserver()
        // While the second scan runs, the first job's cancel comes.
        second.onProgress = { _ in first.cancel() }
        let scanned = try session.scan(observer: second)
        XCTAssertTrue(first.isCancelled())
        XCTAssertEqual(scanned.phase, .reviewing)
    }

    // MARK: #681, a job beside the library

    /// The library reads a session's file while a job runs on it.
    func testTheLibraryReadsASessionWhileItsJobRuns() throws {
        let core = try core()
        let session = try imported(core)
        let done = expectation(description: "scan")
        DispatchQueue.global().async {
            _ = try? session.scan(observer: TestObserver())
            done.fulfill()
        }
        for _ in 0..<50 {
            XCTAssertEqual(core.library.snapshot().documents.count, 1)
            XCTAssertNotNil((session as? RealSession)?.vaultID)
        }
        wait(for: [done], timeout: 30)
    }

    // MARK: Try a sample

    /// The sample's names are found as the platforms' search finds them:
    /// a name typed with é as one character matches the text's e and
    /// combining accent (`occurrences`). Swift's byte ranges took the
    /// wording's length and cut the name short.
    func testTheSampleFindsANameSpelledEitherWay() throws {
        let decomposed = "Jose\u{301} Martin signed. Jose\u{301} Martin left."
        let session = try imported(core(), text: decomposed)
        let proposed = try session.propose([SampleDocument.Name(wording: "Jos\u{E9} Martin", category: .person)])
        XCTAssertEqual(proposed.candidates.count, 2)
        XCTAssertEqual(proposed.candidates.map(\.original), ["Jose\u{301} Martin", "Jose\u{301} Martin"])
        XCTAssertEqual(proposed.candidates.map(\.original.utf8.count), [13, 13], "the whole name, accent and all")
        XCTAssertEqual(proposed.phase, .reviewing)
    }

    // MARK: Document summaries

    /// Delete from the list, for a document not opened since mdoc started:
    /// the list opened none, so there is no session to delete through.
    func testDeletingADocumentNotOpenedThisRun() throws {
        let vaultID = try XCTUnwrap((try imported(core()) as? RealSession)?.vaultID)
        let library = try core().library
        let id = try XCTUnwrap(library.snapshot().documents.first?.id)
        XCTAssertEqual(id.rawValue, vaultID, "known by its Vault id")
        try library.deleteDocument(id)
        XCTAssertTrue(library.snapshot().documents.isEmpty)
        XCTAssertThrowsError(try XCTUnwrap(library as? RealLibrary).vault.document(id: vaultID))
    }
}
