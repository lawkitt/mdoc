import UIKit
import XCTest
@testable import mdoc

final class TextOffsetsTests: XCTestCase {
    func testOffsetsOutsideTheTextAreClamped() {
        let offsets = TextOffsets("ab")
        XCTAssertEqual(offsets.utf16(-3), 0)
        XCTAssertEqual(offsets.utf16(99), 2)
    }
}

final class MarkdownStylerTests: XCTestCase {
    func testCandidatesBecomeCandidateLinksAtTheirRanges() throws {
        let seeded = try Fixture.seeded()
        let snapshot = try seeded.session(seeded.letter).snapshot()
        XCTAssertFalse(snapshot.candidates.isEmpty)
        let text = MarkdownStyler(traits: UITraitCollection(), selected: nil).attributedText(for: snapshot)
        let offsets = TextOffsets(snapshot.markdown)
        for candidate in snapshot.candidates {
            let range = offsets.nsRange(candidate.range)
            let link = text.attribute(.link, at: range.location, effectiveRange: nil) as? URL
            XCTAssertEqual(link.flatMap(MarkdownStyler.candidateID), candidate.id)
            XCTAssertEqual(text.attributedSubstring(from: range).string, candidate.original)
        }
    }

    func testCandidateLinkRoundTrips() {
        let id = CandidateID(rawValue: "m12")
        XCTAssertEqual(MarkdownStyler.candidateID(from: MarkdownStyler.link(for: id)), id)
        XCTAssertNil(MarkdownStyler.candidateID(from: URL(string: "https://example.com")!))
    }
}
