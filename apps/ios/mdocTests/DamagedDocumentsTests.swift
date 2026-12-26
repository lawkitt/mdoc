import XCTest
@testable import mdoc

/// Documents whose file is damaged (#2064): where they are listed, and
/// Delete of one alone, through the real core and really damaged files.
@MainActor
final class DamagedDocumentsTests: XCTestCase {
    private var storage: MdocStorage!

    override func setUpWithError() throws {
        storage = try Fixture.temporaryStorage()
    }

    override func tearDown() {
        try? FileManager.default.removeItem(at: storage.root)
    }

    /// The app as a launch opens it.
    private func launch() throws -> AppModel {
        let core = try RealCore.make(storage: storage, keys: FixedVaultKeyStore(), physicalMemory: Fixture.belowFloor)
        return AppModel(
            core: core, storage: storage, background: NoBackgroundContinuation(),
            downloader: FakeModelDownloader(seconds: 0), network: FakeNetwork(.wifi), preferences: Fixture.preferences())
    }

    /// Saves a document with `text`; returns its id in the Vault.
    private func save(_ title: String, _ text: String, into project: ProjectID?, in app: AppModel) throws -> String {
        let session = try app.library.importDocument(
            PendingImport(source: .text(text), suggestedTitle: title), title: title, into: project)
        _ = try session.recognize(observer: TestObserver())
        _ = try session.scan(observer: TestObserver())
        return try XCTUnwrap((session as? RealSession)?.vaultID)
    }

    private func file(_ id: String) -> URL {
        storage.vault.appendingPathComponent("docs/\(id)/doc.enc")
    }

    private func titles(_ documents: [LibraryDocument]) -> [String] { documents.map(\.title) }

    func testADamagedDocumentIsListedWhereItBelongsAndDeletedAlone() throws {
        var app = try launch()
        let project = try XCTUnwrap(app.library.createProject(named: "Ellison")).id
        let letter = try save("Letter", "Nothing here.", into: project, in: app)
        _ = try save("Note", "Nothing here.", into: project, in: app)
        let draft = try save("Draft", "Nothing here.", into: nil, in: app)
        app.saveChanges()
        // A launch takes the titles in, for when a file no longer says its own.
        _ = try launch()
        let whole = try Data(contentsOf: file(draft))
        for id in [letter, draft] { try Data("damaged".utf8).write(to: file(id)) }

        app = try launch()
        XCTAssertEqual(titles(app.library.documents), ["Note"])
        XCTAssertEqual(titles(app.library.damaged(in: project)), ["Letter"])
        XCTAssertEqual(titles(app.library.damaged(in: nil)), ["Draft"])

        // The locked phone reads no file: no row then, and all are back.
        ProtectedData.isAvailable = false
        defer { ProtectedData.isAvailable = true }
        app.library.refresh()
        XCTAssertEqual(app.library.damaged(in: nil), [])
        ProtectedData.isAvailable = true
        app.saveDeferred()
        XCTAssertEqual(titles(app.library.damaged(in: nil)), ["Draft"])

        // Whole again, but its read refused, and then back: it stays.
        let asked = try XCTUnwrap(app.library.damaged(in: nil).first)
        try whole.write(to: file(draft))
        try FileManager.default.setAttributes([.posixPermissions: 0], ofItemAtPath: file(draft).path)
        app.deleteDamaged(asked)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file(draft).path)
        app.deleteDamaged(asked)
        XCTAssertEqual(Set(titles(app.library.documents)), ["Note", "Draft"])

        // Its Project's names, lost too, are built again and told of, also
        // when another toast takes the notice's place.
        try Data("damaged".utf8).write(to: storage.vault.appendingPathComponent("names/\(project.rawValue).enc"))
        while let toast = app.toast { app.toastEnded(toast.id) }
        app.deleteDamaged(try XCTUnwrap(app.library.damaged(in: project).first))
        app.show(ToastMessage(text: "Moved", actionTitle: "Undo", action: {}))
        var told: [String] = []
        while let toast = app.toast {
            told.append(toast.text)
            app.toastEnded(toast.id)
        }
        XCTAssertEqual(told.filter { $0.contains("Ellison") }.count, 1, "\(told)")
        XCTAssertEqual(titles(app.library.damaged(in: project)), [])
        XCTAssertFalse(FileManager.default.fileExists(atPath: file(letter).path))
        XCTAssertEqual(Set(titles(try launch().library.documents)), ["Note", "Draft"])
    }

    /// Nobody can say the title or the Project of one damaged with the
    /// manifest gone: every Project's text waits, and the refusal leads to it.
    func testARefusedCopyLeadsToADamagedDocumentOfNoKnownProject() async throws {
        var app = try launch()
        let project = try XCTUnwrap(app.library.createProject(named: "Ellison")).id
        let note = try save("Note", "Nothing here.", into: project, in: app)
        let lost = try save("Lost", "Nothing here.", into: nil, in: app)
        app.saveChanges()
        try Data("damaged".utf8).write(to: file(lost))
        try FileManager.default.removeItem(at: storage.vault.appendingPathComponent("manifest.enc"))

        app = try launch()
        app.open(DocumentID(rawValue: note))
        let model = try XCTUnwrap(app.openModel)
        await model.checkSaved().value
        let refusal = try XCTUnwrap(model.handOffRefusal)
        model.take(try XCTUnwrap(model.step(for: refusal)))
        guard case .damaged(let document) = app.navigator.presentation else { return XCTFail("\(refusal)") }
        XCTAssertEqual(app.library.damaged(in: nil), [document])
        app.deleteDamaged(document)
        XCTAssertEqual(app.library.damaged(in: nil), [])
        await model.checkSaved().value
        XCTAssertNil(model.handOffRefusal, "the open document may leave now")
    }
}
