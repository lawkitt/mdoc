import XCTest
@testable import mdoc

/// The privacy manifests the app's bundle ships (ADR 0097): no tracking,
/// no data collected. The unit tests run inside the app, so `Bundle.main` is
/// mdoc.
final class BuildInfoTests: XCTestCase {

    func testTheAppShipsItsPrivacyManifest() throws {
        let url = try XCTUnwrap(Bundle.main.url(forResource: "PrivacyInfo", withExtension: "xcprivacy"))
        let plist = try PropertyListSerialization.propertyList(from: Data(contentsOf: url), format: nil)
        let manifest = try XCTUnwrap(plist as? [String: Any])
        XCTAssertEqual(manifest["NSPrivacyTracking"] as? Bool, false)
        XCTAssertEqual((manifest["NSPrivacyCollectedDataTypes"] as? [Any])?.count, 0)
        let reasons = (manifest["NSPrivacyAccessedAPITypes"] as? [[String: Any]] ?? [])
            .compactMap { $0["NSPrivacyAccessedAPIType"] as? String }
        XCTAssertTrue(reasons.contains("NSPrivacyAccessedAPICategoryUserDefaults"))
    }

    /// Apple checks each binary in the bundle against its own manifest.
    func testEveryEmbeddedBundleShipsAPrivacyManifest() {
        let app = Bundle.main.bundleURL
        for bundle in [
            "PlugIns/RestoreExtension.appex", "Frameworks/MdocFFI.framework", "Frameworks/pdfium.framework",
        ] {
            let manifest = app.appending(path: "\(bundle)/PrivacyInfo.xcprivacy")
            XCTAssertTrue(FileManager.default.fileExists(atPath: manifest.path), "\(bundle) has no privacy manifest")
        }
    }
}
