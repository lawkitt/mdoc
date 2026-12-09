import UIKit
import XCTest
@testable import mdoc

/// A renamed document (#1076 C, #1091) keeps its kind and its Original,
/// on the real core, driven through `AppModel` as the screens drive it.
@MainActor
final class ProjectsLibraryTests: XCTestCase {
    /// The app's model over `core`, as a launch makes it.
    private func app(_ core: Core, _ storage: MdocStorage) -> AppModel {
        AppModel(
            core: core, storage: storage,
            background: NoBackgroundContinuation(), downloader: FakeModelDownloader(seconds: 0),
            network: FakeNetwork(.wifi), preferences: Fixture.preferences())
    }

    /// The error the app presents, if it presents one.
    private func error(_ app: AppModel) -> String? {
        if case .error(let message) = app.navigator.presentation { message } else { nil }
    }

    // MARK: Renaming a document

    /// A text PDF, Unfiled, read: its received file goes with its first
    /// save, which keeps it in the Vault.
    private func importedPDF(_ core: Core, _ storage: MdocStorage) throws -> (DocumentID, URL) {
        let folder = storage.url(.intake).appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let pdf = folder.appendingPathComponent("upload.pdf")
        try UIGraphicsPDFRenderer(bounds: CGRect(x: 0, y: 0, width: 300, height: 200)).writePDF(to: pdf) { context in
            context.beginPage()
            NSString(string: "Reply to maya.ellison@example.com").draw(at: CGPoint(x: 20, y: 20), withAttributes: nil)
        }
        let session = try core.library.importDocument(.file(pdf, .pdf), title: "Statement", into: nil)
        XCTAssertEqual(session.snapshot().original, .pdf(.file(folder.appendingPathComponent("Statement.pdf"))), "shown while it is read")
        _ = try session.recognize(observer: TestObserver())
        XCTAssertFalse(FileManager.default.fileExists(atPath: folder.path), "the intake files went at its first save")
        return (session.id, folder)
    }

    /// Rename keeps the document as it was: it lists as a PDF after mdoc
    /// restarts, under its new title, with its Original, and Delete removes
    /// it from the Vault.
    func testARenamedDocumentKeepsItsKind() throws {
        let (core, storage) = try Fixture.core()
        let (id, _) = try importedPDF(core, storage)
        let app = self.app(core, storage)
        app.open(id)
        let model = try XCTUnwrap(app.openModel)

        app.rename(id, to: "Bank statement")
        XCTAssertNil(error(app))
        XCTAssertEqual(model.snapshot.title, "Bank statement")
        app.showStart()

        // mdoc restarts: the library is read again from the Vault.
        let relaunched = self.app(
            try RealCore.make(storage: storage, keys: FixedVaultKeyStore(), physicalMemory: Fixture.belowFloor), storage)
        let row = try XCTUnwrap(relaunched.library.documents.first { $0.title == "Bank statement" })
        XCTAssertEqual(row.kind, .pdf, "it lists as a PDF")
        XCTAssertNil(row.projectID)
        relaunched.open(row.id)
        let reopened = try XCTUnwrap(relaunched.openModel)
        XCTAssertEqual(reopened.snapshot.title, "Bank statement")
        XCTAssertTrue(reopened.hasOriginal, "its original is viewed from the Vault")
        XCTAssertTrue(reopened.panes(in: .compact).contains(.pane(.original)), "the Original pane is offered")

        relaunched.delete(row.id)
        relaunched.commitPendingDelete()
        XCTAssertNil(error(relaunched))
        let library = try XCTUnwrap(relaunched.core.library as? RealLibrary)
        XCTAssertTrue(library.vault.documents().isEmpty, "Delete removes it from the Vault")
    }
}
