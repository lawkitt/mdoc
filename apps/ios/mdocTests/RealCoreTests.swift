import Foundation
import struct MdocFFI.ModelFile
import UIKit
import XCTest
@testable import mdoc

/// The app's protocols over the Rust core: import, scan with the structured
/// rules (no model), review, hand-off and restore, through `RealCore`.
final class RealCoreTests: XCTestCase {
    private var storage: MdocStorage!

    override func setUpWithError() throws {
        storage = try Fixture.temporaryStorage()
    }

    override func tearDown() {
        try? FileManager.default.removeItem(at: storage.root)
    }

    private func core() throws -> Core {
        try RealCore.make(storage: storage, keys: FixedVaultKeyStore(), physicalMemory: Fixture.belowFloor)
    }

    private static let letter = """
        # Letter

        Please reply to maya.ellison@example.com or call 01632 960 418.
        Ms Ellison's account: GB82 WEST 1234 5698 7654 32.
        """

    /// Import, rules-only scan and a review, saved into the Project
    /// "Ellison", which it was started from.
    private func reviewed(_ core: Core) throws -> any mdoc.DocumentSession {
        let ellison = try Fixture.createProject("Ellison", in: core)
        let session = try core.library.importDocument(.text(Self.letter), title: "Letter", into: ellison)
        XCTAssertNil(session.snapshot().phase, "recognizing")
        let imported = try session.recognize(observer: TestObserver())
        XCTAssertEqual(imported.phase, .unscanned)
        XCTAssertEqual(imported.projectName, "Ellison")
        let scanned = try session.scan(observer: TestObserver())
        XCTAssertEqual(scanned.phase, .reviewing)
        XCTAssertTrue(scanned.candidates.contains { $0.original == "maya.ellison@example.com" && $0.category == .email })
        return session
    }

    func testShareWaitsForReviewThenRestoresWithTheProject() throws {
        let core = try core()
        let session = try reviewed(core)
        // The core refuses while proposals wait, with how many.
        let pending = session.snapshot().pendingCount
        let names = session.snapshot().identities.filter { $0.state == .proposed }.count
        XCTAssertThrowsError(try session.copyForAI()) { error in
            XCTAssertEqual(error as? CoreError, .handOffRefused(.namesToDecide(names: names, proposals: pending)))
        }
        let ready = try session.replaceAllPending()
        XCTAssertEqual(ready.phase, .ready)
        let handOff = try session.copyForAI()
        XCTAssertTrue(handOff.text.hasPrefix("Note: names and other identifying details"))
        XCTAssertFalse(handOff.text.contains("maya.ellison@example.com"))
        XCTAssertNeutralShareName(handOff.fileName, asFile: true)

        let alias = try XCTUnwrap(ready.candidates.first { $0.category == .email }?.alias)
        let restored = try session.restoreReply("Write to \(alias) by Friday. \(alias.dropLast())9 is new.")
        XCTAssertEqual(restored.reply?.restored.text.hasPrefix("Write to maya.ellison@example.com by Friday."), true)
        XCTAssertEqual(restored.reply?.restored.unresolvedCount, 1)
        XCTAssertEqual(restored.reply?.aliasText.hasPrefix("Write to \(alias)"), true)
    }

    /// Copy for AI and Share remember where the text went, by id only:
    /// the Restore extension restores with it by default (#1091, the
    /// maintainer's (a)).
    func testSharingRemembersThePlaceForRestore() throws {
        let core = try core()
        let session = try reviewed(core)
        let ready = try session.replaceAllPending()
        XCTAssertNil(RestorePlaceFile(storage).read())
        _ = try session.copyForAI()
        XCTAssertEqual(RestorePlaceFile(storage).read(), .project(try XCTUnwrap(ready.projectID)))

        let memo = try core.library.importDocument(.text("Write to ann@example.com."), title: "Memo", into: nil)
        _ = try memo.recognize(observer: TestObserver())
        _ = try memo.scan(observer: TestObserver())
        _ = try memo.replaceAllPending()
        _ = try memo.copyForAI()
        let memoID = try XCTUnwrap((memo as? RealSession)?.vaultID)
        XCTAssertEqual(RestorePlaceFile(storage).read(), .document(DocumentID(rawValue: memoID)))
        let file = try String(contentsOf: storage.restorePlace, encoding: .utf8)
        XCTAssertEqual(file, "{\"document\":\"\(memoID)\"}", "the id only")
    }

    /// A scan that found nothing is still a scan (#673): after mdoc
    /// restarts the document is ready, not offered Find names again.
    func testAScanThatFoundNothingStaysScannedAfterARestart() throws {
        let session = try core().library.importDocument(
            .text("# Note\n\nNothing to hide here."), title: "Note", into: nil)
        _ = try session.recognize(observer: TestObserver())
        let scanned = try session.scan(observer: TestObserver())
        XCTAssertTrue(scanned.candidates.isEmpty)
        XCTAssertEqual(scanned.phase, .ready)
        let reopened = try core().library
        XCTAssertEqual(reopened.snapshot().documents.first?.phase, .ready)
        let id = try XCTUnwrap(reopened.snapshot().documents.first?.id)
        XCTAssertEqual(try reopened.session(for: id).snapshot().phase, .ready)
    }

    func testReopenedLibraryKeepsTheDocumentAndProject() throws {
        let core = try core()
        let session = try reviewed(core)
        _ = try session.replaceAllPending()
        // Saved once mdoc leaves the foreground, if not before.
        try core.library.saveChanges()
        let reopened = try self.core().library.snapshot()
        XCTAssertEqual(reopened.documents.count, 1)
        XCTAssertEqual(reopened.documents.first?.phase, .ready)
        XCTAssertEqual(reopened.projects.map(\.name), ["Ellison"])
    }

    /// Find names that ends while the phone is locked cannot write the
    /// library (Data Protection Complete): the result shows at once and is
    /// saved on unlock. Unlocked, a failed save is still an error.
    func testAScanThatEndsWhileLockedIsSavedOnUnlock() throws {
        let core = try core()
        let session = try core.library.importDocument(.text(Self.letter), title: "Letter", into: nil)
        _ = try session.recognize(observer: TestObserver())
        // Unwritable, as the Vault's folders are once the phone locks.
        try Fixture.setVault(storage, writable: false)
        defer {
            try? Fixture.setVault(storage, writable: true)
            ProtectedData.isAvailable = true
        }
        XCTAssertThrowsError(try session.scan(observer: TestObserver()), "unlocked, a failed save is an error")
        ProtectedData.isAvailable = false
        let scanned = try session.scan(observer: TestObserver())
        XCTAssertEqual(scanned.phase, .reviewing)
        let vaultID = try XCTUnwrap((session as? RealSession)?.vaultID)
        let library = try XCTUnwrap(core.library as? RealLibrary)
        XCTAssertEqual(try library.vault.document(id: vaultID).phase, .unscanned, "not saved while locked")
        XCTAssertEqual(try core.library.saveDeferred(), [], "still locked")
        // Unlocked but still failing (a full disk): reported, and kept.
        ProtectedData.isAvailable = true
        XCTAssertThrowsError(try core.library.saveDeferred())
        try Fixture.setVault(storage, writable: true)
        XCTAssertEqual(try core.library.saveDeferred(), [session.id])
        XCTAssertEqual(try self.core().library.snapshot().documents.first?.phase, .reviewing)
        XCTAssertEqual(try core.library.saveDeferred(), [], "saved once")
    }

    func testAScanNeedsOCRToReadAPhoto() throws {
        let core = try core()
        let image = UIGraphicsImageRenderer(size: CGSize(width: 10, height: 10)).jpegData(withCompressionQuality: 0.9) { _ in }
        let folder = storage.url(.intake).appendingPathComponent("photo", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let url = folder.appendingPathComponent("page-1.jpg")
        try image.write(to: url)
        let session = try core.library.importDocument(.photos([url]), title: "Receipt", into: nil)
        XCTAssertThrowsError(try session.recognize(observer: TestObserver())) { error in
            XCTAssertEqual(error as? CoreError, .modelMissing)
        }
        XCTAssertTrue(FileManager.default.fileExists(atPath: folder.appendingPathComponent("Receipt.jpg").path))
    }

    /// A title lists as typed (no "Sample- services agreement"), and Rename
    /// keeps the open session, which saves on into the Vault.
    func testRenameKeepsTheTitleAsTypedAndTheSession() throws {
        let core = try core()
        let title = "Sample: services agreement"
        let session = try core.library.importDocument(.text(Self.letter), title: title, into: nil)
        _ = try session.recognize(observer: TestObserver())
        XCTAssertEqual(core.library.snapshot().documents.map(\.title), [title])

        try core.library.renameDocument(session.id, to: "Services: final")
        XCTAssertEqual(session.snapshot().title, "Services: final")
        let renamed = core.library.snapshot()
        XCTAssertEqual(renamed.documents.map(\.title), ["Services: final"])
        XCTAssertTrue(renamed.projects.isEmpty, "Unfiled: no Project follows it")
        XCTAssertEqual(renamed.documents.first?.id, session.id)
        _ = try session.scan(observer: TestObserver())
        XCTAssertEqual(try session.replaceAllPending().phase, .ready)
        XCTAssertThrowsError(try core.library.renameDocument(session.id, to: "  ")) { error in
            XCTAssertEqual(error as? CoreError, .invalid("A document needs a title."))
        }

        // Replace all is saved once mdoc leaves the foreground, if not before.
        try core.library.saveChanges()
        let reopened = try self.core().library.snapshot()
        XCTAssertEqual(reopened.documents.map(\.title), ["Services: final"])
        XCTAssertEqual(reopened.documents.first?.phase, .ready)
    }

    /// A fresh import is never Ready before a scan on a phone that can find
    /// names, even before the name finder is installed. Below the floor it
    /// is, with its names decided by hand, but only once the user said "I
    /// checked the names myself" of its text (item 48): saved, it is not
    /// Ready yet. Both stay unscanned, so the lists keep their labels
    /// (#1091 Q4).
    func testAFreshImportIsReadyBeforeAScanOnlyBelowTheFloor() throws {
        for (memory, ready) in [(Fixture.detectorTier, false), (Fixture.belowFloor, true)] {
            let core = try RealCore.make(storage: try Fixture.temporaryStorage(), keys: FixedVaultKeyStore(), physicalMemory: memory)
            let library = try XCTUnwrap(core.library as? RealLibrary)
            let session = try core.library.importDocument(.text("# Note\n\nNothing to hide."), title: "Note", into: nil)
            _ = try session.recognize(observer: TestObserver())
            let id = try XCTUnwrap((session as? RealSession)?.vaultID)
            XCTAssertEqual(try library.vault.readiness(id: id), .notReviewed, "memory \(memory): saved, not checked")
            XCTAssertThrowsError(try library.vault.textForAi(id: id), "memory \(memory)")

            XCTAssertThrowsError(try session.copyForAI(), "memory \(memory)") { error in
                let asked = memory == Fixture.belowFloor
                XCTAssertEqual(
                    error as? CoreError == .handOffRefused(.namesNotChecked), asked, "memory \(memory): \(error)")
            }
            XCTAssertEqual(try session.confirmNamesChecked(), memory == Fixture.belowFloor, "memory \(memory)")
            XCTAssertEqual(try library.vault.readiness(id: id) == .ready, ready, "memory \(memory): checked")
            XCTAssertEqual(try library.vault.document(id: id).phase, .unscanned, "memory \(memory)")
            XCTAssertEqual(core.library.snapshot().documents.first?.phase, .unscanned)
        }
    }

    /// Below the floor the rule pack runs over a fresh paste at its first
    /// save, so its email is proposed before anyone is asked whether the
    /// names were checked (item 48).
    func testAFreshPasteBelowTheFloorProposesItsEmail() throws {
        let core = try core()
        let session = try core.library.importDocument(.text(Self.letter), title: "Letter", into: nil)
        let read = try session.recognize(observer: TestObserver())
        XCTAssertEqual(read.phase, .unscanned)
        XCTAssertTrue(
            read.candidates.contains { $0.original == "maya.ellison@example.com" && $0.state == .proposed },
            "\(read.candidates.map(\.original))")
        XCTAssertThrowsError(try session.copyForAI()) { error in
            guard case CoreError.handOffRefused(.namesToDecide) = error else { return XCTFail("\(error)") }
        }
    }

    /// A saved PDF's original is viewed from the Vault (#1091 Decision 24):
    /// from memory when small; otherwise decrypted into the app's viewing
    /// cache, the copy going when the document closes and at launch.
    func testAnOriginalIsViewedFromMemoryOrACacheWipedOnClose() throws {
        let core = try core()
        let library = try XCTUnwrap(core.library as? RealLibrary)
        let folder = storage.url(.intake).appendingPathComponent("import", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let pdf = folder.appendingPathComponent("upload.pdf")
        try UIGraphicsPDFRenderer(bounds: CGRect(x: 0, y: 0, width: 300, height: 200)).writePDF(to: pdf) { context in
            context.beginPage()
            NSString(string: "Reply to maya.ellison@example.com").draw(at: CGPoint(x: 20, y: 20), withAttributes: nil)
        }
        let bytes = try Data(contentsOf: pdf)
        let session = try core.library.importDocument(.file(pdf, .pdf), title: "Statement", into: nil)
        guard case .pdf(let original) = try session.recognize(observer: TestObserver()).original,
              case .stored = original else { return XCTFail("viewed from the Vault") }
        guard case .memory(let data) = try original.resolved() else { return XCTFail("small: in memory") }
        XCTAssertEqual(data.bytes, bytes)
        XCTAssertTrue(try FileManager.default.contentsOfDirectory(atPath: storage.viewing.path).isEmpty, "no copy on disk")

        // Over the limit (lowered here), in a fresh run: a viewing copy.
        library.originalsInMemory = 0
        let vaultID = try XCTUnwrap((session as? RealSession)?.vaultID)
        let large = try Self.storedPDF(try reopenedOriginal(library, vaultID))
        guard case .file(let copy) = try large.resolved(), case .stored(let stored) = large else {
            return XCTFail("large: a viewing copy")
        }
        XCTAssertTrue(copy.path.hasPrefix(storage.viewing.path))
        XCTAssertEqual(try Data(contentsOf: copy), bytes)
        XCTAssertEqual(try copy.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup, true)
        stored.close()
        XCTAssertFalse(FileManager.default.fileExists(atPath: copy.path), "wiped on close")

        _ = try large.resolved()
        XCTAssertFalse(try FileManager.default.contentsOfDirectory(atPath: storage.viewing.path).isEmpty)
        _ = try self.core()
        XCTAssertTrue(try FileManager.default.contentsOfDirectory(atPath: storage.viewing.path).isEmpty, "wiped at launch")
    }

    /// Document `id`'s original as a fresh session shows it.
    private func reopenedOriginal(_ library: RealLibrary, _ id: String) throws -> OriginalSource {
        let other = try RealCore.make(storage: storage, keys: FixedVaultKeyStore(), physicalMemory: Fixture.belowFloor)
        let otherLibrary = try XCTUnwrap(other.library as? RealLibrary)
        otherLibrary.originalsInMemory = library.originalsInMemory
        return try other.library.session(for: DocumentID(rawValue: id)).snapshot().original
    }

    private static func storedPDF(_ original: OriginalSource) throws -> OriginalBytes {
        guard case .pdf(let bytes) = original, case .stored = bytes else { throw CoreError.notFound }
        return bytes
    }

    func testAWrongDownloadIsRefused() throws {
        let setup = RealSetup(storage: storage, physicalMemory: Fixture.belowFloor)
        let request = try XCTUnwrap(setup.downloadRequests(for: "ocr-english-russian").first)
        let file = storage.url(.downloads).appendingPathComponent("wrong")
        try Data("not a model".utf8).write(to: file)
        XCTAssertThrowsError(try setup.install(request, from: file))
        XCTAssertTrue(FileManager.default.fileExists(atPath: file.path))
    }
}

extension RealCoreTests {
    func testAPendingImportSurvivesARestart() throws {
        let first = try core().library.importDocument(.text(Self.letter), title: "Letter", into: nil)
        // mdoc stops before recognition runs; the next launch finds it.
        let core = try core()
        let pending = try XCTUnwrap(core.library.snapshot().documents.first { $0.id == first.id })
        XCTAssertNil(pending.phase, "recognizing")
        let session = try core.library.session(for: first.id)
        XCTAssertEqual(try session.recognize(observer: TestObserver()).phase, .unscanned)
        // Saved, it is no longer pending: one document, not two.
        XCTAssertEqual(try self.core().library.snapshot().documents.count, 1)
    }

    func testDeletingAnImportRemovesItsSourceFiles() throws {
        let core = try core()
        let folder = storage.url(.intake).appendingPathComponent("import", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let pdf = folder.appendingPathComponent("upload.pdf")
        try UIGraphicsPDFRenderer(bounds: CGRect(x: 0, y: 0, width: 300, height: 200)).writePDF(to: pdf) { context in
            context.beginPage()
            NSString(string: "Reply to maya.ellison@example.com").draw(at: CGPoint(x: 20, y: 20), withAttributes: nil)
        }
        let session = try core.library.importDocument(.file(pdf, .pdf), title: "Statement", into: nil)
        XCTAssertEqual(session.snapshot().original, .pdf(.file(folder.appendingPathComponent("Statement.pdf"))))
        _ = try session.recognize(observer: TestObserver())
        XCTAssertFalse(FileManager.default.fileExists(atPath: folder.path), "gone at its first save")
        try core.library.deleteDocument(session.id)
        XCTAssertTrue(core.library.snapshot().documents.isEmpty)
        XCTAssertTrue(try self.core().library.snapshot().documents.isEmpty)
    }

    func testDeletingAPendingImportRemovesItsSourceFiles() throws {
        let core = try core()
        let folder = storage.url(.intake).appendingPathComponent("scan", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let page = folder.appendingPathComponent("page-1.jpg")
        try UIGraphicsImageRenderer(size: CGSize(width: 10, height: 10)).jpegData(withCompressionQuality: 0.9) { _ in }.write(to: page)
        let session = try core.library.importDocument(.scan([page]), title: "Scan", into: nil)
        try core.library.deleteDocument(session.id)
        XCTAssertFalse(FileManager.default.fileExists(atPath: folder.path))
        XCTAssertTrue(try self.core().library.snapshot().documents.isEmpty)
    }
}

// MARK: Delete Project's writes (#1140)

extension RealCoreTests {
    /// The Project a pending import's record names, or nil when no record
    /// is left; `.some(nil)` is Unfiled.
    private func recordedProject(_ document: DocumentID, in storage: MdocStorage) -> String?? {
        PendingImports(storage: storage).all().first { $0.id == document }.map(\.projectID)
    }

    /// An import not read yet that was to join a Project deleted with its
    /// documents moved to Unfiled has its record moved to Unfiled before
    /// the Project goes: a stop between the two writes leaves no record
    /// naming a Project that is gone. A record that can't be written stops
    /// the delete; a delete that fails puts the record back.
    func testAProjectDeleteMovesAPendingImportsRecordFirst() throws {
        let seeded = try Fixture.seeded()
        let library = try XCTUnwrap(seeded.library as? RealLibrary)
        let ellison = seeded.ellison.rawValue
        let note = try library.importDocument(.text("Ann Lee signed."), title: "Note", into: seeded.ellison)
        XCTAssertEqual(recordedProject(note.id, in: seeded.storage), .some(ellison))

        // The record's folder unwritable: written after the Project's
        // delete, the record would still name the Project, as after a stop
        // between the two.
        try Fixture.setFolder(seeded.storage.intake, writable: false)
        defer { try? Fixture.setFolder(seeded.storage.intake, writable: true) }
        XCTAssertThrowsError(try library.deleteProject(seeded.ellison, documents: .moveToUnfiled))
        try Fixture.setFolder(seeded.storage.intake, writable: true)
        XCTAssertTrue(library.vault.projects().contains { $0.id == ellison }, "the Project stays")
        XCTAssertEqual(recordedProject(note.id, in: seeded.storage), .some(ellison))
        XCTAssertEqual(note.snapshot().projectID, seeded.ellison)

        // The record unreadable: not taken for no record, it stops the
        // delete too.
        let record = seeded.storage.intake.appendingPathComponent("pending.json")
        try FileManager.default.setAttributes([.posixPermissions: 0o000], ofItemAtPath: record.path)
        defer { try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: record.path) }
        XCTAssertThrowsError(try library.deleteProject(seeded.ellison, documents: .moveToUnfiled))
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: record.path)
        XCTAssertTrue(library.vault.projects().contains { $0.id == ellison }, "the Project stays")
        XCTAssertEqual(recordedProject(note.id, in: seeded.storage), .some(ellison))

        // The Vault unwritable: the delete fails, and the record is back.
        try Fixture.setVault(seeded.storage, writable: false)
        defer { try? Fixture.setVault(seeded.storage, writable: true) }
        XCTAssertThrowsError(try library.deleteProject(seeded.ellison, documents: .moveToUnfiled))
        try Fixture.setVault(seeded.storage, writable: true)
        XCTAssertEqual(recordedProject(note.id, in: seeded.storage), .some(ellison))
        XCTAssertEqual(note.snapshot().projectID, seeded.ellison)

        try library.deleteProject(seeded.ellison, documents: .moveToUnfiled)
        XCTAssertEqual(recordedProject(note.id, in: seeded.storage), .some(nil))
        XCTAssertNil(note.snapshot().projectID)
    }

    /// An import's first save that lands as Delete Project lists the
    /// Project's documents is not missed: moved, its session shows it in
    /// Unfiled; deleted, its session goes with it.
    func testAFirstSaveAsAProjectIsDeletedIsNotMissed() throws {
        for documents in [ProjectDeletion.moveToUnfiled, .deleteDocuments] {
            let seeded = try Fixture.seeded()
            let library = try XCTUnwrap(seeded.library as? RealLibrary)
            let note = try library.importDocument(.text("Ann Lee signed."), title: "Note", into: seeded.ellison)
            library.listingProject = {
                library.listingProject = nil
                do {
                    _ = try note.recognize(observer: TestObserver())
                } catch {
                    XCTFail("its first save: \(error)")
                }
            }
            try library.deleteProject(seeded.ellison, documents: documents)
            XCTAssertNil(library.listingProject, "it saved while the Project was listed")
            let vaultID = try XCTUnwrap((note as? RealSession)?.vaultID)
            switch documents {
            case .moveToUnfiled:
                XCTAssertNil(try library.vault.document(id: vaultID).projectId, "moved in the Vault")
                XCTAssertNil(note.snapshot().projectID, "and shown in Unfiled")
            case .deleteDocuments:
                XCTAssertThrowsError(try library.vault.document(id: vaultID), "deleted in the Vault")
                XCTAssertFalse(library.snapshot().documents.contains { $0.id == note.id }, "and listed nowhere")
            }
        }
    }
}

/// The Keychain store, on the Simulator's keychain under a test service.
final class KeychainVaultKeyStoreTests: XCTestCase {
    func testTheKeyIsMadeOnceAndKept() throws {
        let store = KeychainVaultKeyStore(service: "io.github.lawkitt.mdoc.tests", account: UUID().uuidString)
        defer { store.remove() }
        let first = try store.key()
        XCTAssertEqual(first.count, 32)
        XCTAssertEqual(try store.key(), first)
    }
}
