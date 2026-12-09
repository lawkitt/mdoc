import Foundation
import XCTest
@testable import mdoc

final class TextOffsetsTests: XCTestCase {
    func testOffsetsOutsideTheTextAreClamped() {
        let offsets = TextOffsets("ab")
        XCTAssertEqual(offsets.utf16(-3), 0)
        XCTAssertEqual(offsets.utf16(99), 2)
    }
}
