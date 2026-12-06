import XCTest

/// The UI tests wait for an element, its state or a settled screen, never
/// for a fixed time (ADR 0104, Timing).
extension XCUIElement {
    /// Waits up to `timeout` for the element to take taps.
    @discardableResult
    func waitUntilHittable(timeout: TimeInterval) -> Bool {
        wait(until: NSPredicate(format: "isHittable == true"), timeout: timeout)
    }

    /// Waits up to `timeout` for the element to match `predicate`.
    @discardableResult
    func wait(until predicate: NSPredicate, timeout: TimeInterval) -> Bool {
        let matched = XCTNSPredicateExpectation(predicate: predicate, object: self)
        return XCTWaiter().wait(for: [matched], timeout: timeout) == .completed
    }
}

extension MdocUITest {
    /// How long a test waits for something to appear: an element, a value
    /// or a state. A pass waits only until it shows, so the room is for a
    /// slow hosted runner, not a cost to every run. Waits for something to
    /// go away keep their own, shorter timeouts.
    static let timeout: TimeInterval = 15

    /// How long a test looks for something that may rightly never show (a
    /// question only some networks ask, a sheet a step may skip), where the
    /// full `timeout` would slow every run that goes the other way.
    static let probeTimeout: TimeInterval = 5

    /// Waits up to `timeout` for `done`, checking it every `interval` (ten
    /// times a second by default, as XCTest's own waits do) while the run
    /// loop goes on.
    @MainActor
    @discardableResult
    static func wait(timeout: TimeInterval, every interval: TimeInterval = 0.1, until done: () -> Bool) -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while !done() {
            guard Date() < deadline else { return false }
            RunLoop.current.run(until: min(deadline, Date().addingTimeInterval(interval)))
        }
        return true
    }

    /// The first of `elements` to appear within `timeout`, or nil.
    @MainActor
    @discardableResult
    static func firstToAppear(_ elements: [XCUIElement], timeout: TimeInterval) -> XCUIElement? {
        var found: XCUIElement?
        wait(timeout: timeout) {
            found = elements.first(where: \.exists)
            return found != nil
        }
        return found
    }

    /// The screen once it has stopped changing: the same picture for
    /// `steady` seconds. For a screenshot after a scroll, an animation or an
    /// appearance change, where no element says the view has finished
    /// drawing. With `unlike`, first waits for the screen to differ from
    /// that picture: an appearance change draws a moment after it is asked
    /// for. Looks four times a second, letting the run loop go on between
    /// looks: back-to-back screenshots hold up an appearance change on the
    /// Simulator. Gives up after `timeout` and returns the latest picture: a
    /// blinking caret never holds still.
    @MainActor
    @discardableResult
    static func settledScreen(
        unlike previous: XCUIScreenshot? = nil, steady: TimeInterval = 0.5, timeout: TimeInterval = 5
    ) -> XCUIScreenshot {
        let deadline = Date().addingTimeInterval(timeout)
        func look() -> (XCUIScreenshot, Data) {
            let screen = XCUIScreen.main.screenshot()
            return (screen, screen.pngRepresentation)
        }
        func pause() { RunLoop.current.run(until: min(deadline, Date().addingTimeInterval(0.25))) }
        var (latest, latestPNG) = look()
        if let before = previous?.pngRepresentation {
            while latestPNG == before, Date() < deadline {
                pause()
                (latest, latestPNG) = look()
            }
        }
        var steadySince = Date()
        while Date() < deadline {
            pause()
            let (next, png) = look()
            if png != latestPNG {
                (latest, latestPNG) = (next, png)
                steadySince = Date()
            } else if Date().timeIntervalSince(steadySince) >= steady {
                return next
            }
        }
        return latest
    }

    /// A tap in the text, near its top left: in edit mode with no
    /// selection the keyboard waits for one (ADR 0110). Waits for the
    /// keyboard or its toolbar.
    @MainActor
    static func tapIntoText(_ app: XCUIApplication) {
        let text = app.textViews["document-text"]
        text.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 60, dy: 28)).tap()
        // The toolbar shows with the keyboard; with a hardware keyboard
        // (an iPad Simulator), it shows alone.
        XCTAssertNotNil(
            firstToAppear([app.keyboards.firstMatch, app.buttons["toolbar-bold"]], timeout: 10),
            "a tap in the text brings the keyboard")
    }

    /// Where the caret draws inside `element`, in screen points: the
    /// pixels that change while it blinks, nothing else on screen moving.
    /// Looks at the element's left `share` only, away from the scroll
    /// indicator. Nil when no blink was seen within `timeout`.
    @MainActor
    static func caretRect(in element: XCUIElement, share: CGFloat = 0.6, timeout: TimeInterval = 4) -> CGRect? {
        let frame = element.frame
        let region = CGRect(x: frame.minX, y: frame.minY, width: frame.width * share, height: frame.height)
        func pixels() -> (data: [UInt8], width: Int, height: Int, scale: CGFloat)? {
            let image = XCUIScreen.main.screenshot().image
            guard let cg = image.cgImage else { return nil }
            let scale = CGFloat(cg.width) / image.size.width
            let crop = CGRect(x: region.minX * scale, y: region.minY * scale, width: region.width * scale, height: region.height * scale)
                .integral
            guard let part = cg.cropping(to: crop) else { return nil }
            var data = [UInt8](repeating: 0, count: part.width * part.height * 4)
            guard let context = CGContext(
                data: &data, width: part.width, height: part.height, bitsPerComponent: 8, bytesPerRow: part.width * 4,
                space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
            context.draw(part, in: CGRect(x: 0, y: 0, width: part.width, height: part.height))
            return (data, part.width, part.height, scale)
        }
        guard let first = pixels() else { return nil }
        var box: (minX: Int, minY: Int, maxX: Int, maxY: Int)?
        let deadline = Date().addingTimeInterval(timeout)
        var looks = 0
        while Date() < deadline {
            RunLoop.current.run(until: Date().addingTimeInterval(0.12))
            guard let next = pixels(), next.width == first.width, next.height == first.height else { continue }
            looks += 1
            for y in 0..<first.height {
                for x in 0..<first.width {
                    let index = (y * first.width + x) * 4
                    let change = abs(Int(first.data[index]) - Int(next.data[index]))
                        + abs(Int(first.data[index + 1]) - Int(next.data[index + 1]))
                        + abs(Int(first.data[index + 2]) - Int(next.data[index + 2]))
                    guard change > 90 else { continue }
                    box = box.map { (min($0.minX, x), min($0.minY, y), max($0.maxX, x), max($0.maxY, y)) } ?? (x, y, x, y)
                }
            }
            // A blink seen and a few more looks: it has drawn whole.
            if box != nil, looks >= 12 { break }
        }
        guard let box else { return nil }
        return CGRect(
            x: region.minX + CGFloat(box.minX) / first.scale, y: region.minY + CGFloat(box.minY) / first.scale,
            width: CGFloat(box.maxX - box.minX + 1) / first.scale, height: CGFloat(box.maxY - box.minY + 1) / first.scale)
    }
}

extension MdocUITest {
    /// An item of an open menu by the start of its words ("Not on the page"
    /// for "Not on the page (1)"). iOS 27 drops a SwiftUI menu item's
    /// accessibility identifier, which iOS 26 kept, so the identifiers the
    /// app sets on them name them in code only.
    @MainActor
    static func menuItem(_ words: String, _ app: XCUIApplication) -> XCUIElement {
        app.collectionViews.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", words)).firstMatch
    }

    /// Find in document, then Hide name on its first match; the review bar
    /// that opens on it is ended.
    @MainActor
    static func hideFromFind(_ word: String, _ app: XCUIApplication) {
        app.buttons["title-menu"].tap()
        let find = MdocUITest.menuItem("Find in document", app)
        XCTAssertTrue(find.waitForExistence(timeout: MdocUITest.timeout))
        find.tap()
        typeInFindField(word, app)
        let hide = app.buttons["find-hide-name"]
        XCTAssertTrue(hide.waitForExistence(timeout: MdocUITest.timeout))
        hide.tap()
        let end = app.buttons["review-end"]
        XCTAssertTrue(end.waitForExistence(timeout: 10))
        end.tap()
    }

    /// Types `word` into the open Find sheet's field once it has focus,
    /// which the sheet gives it when it is up (#634), and waits until the
    /// field holds the whole word.
    @MainActor
    static func typeInFindField(_ word: String, _ app: XCUIApplication) {
        let field = app.searchFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: MdocUITest.timeout))
        XCTAssertTrue(field.wait(until: NSPredicate(format: "hasKeyboardFocus == true"), timeout: 10), "the Find field never took focus")
        // The Simulator drops a keystroke now and then while matches load,
        // and the field's value can lag what it shows: a retype after a
        // short wait, sized by that value, once doubled the word (#1255).
        // So wait for the whole word, and only then type it again, into
        // the field its clear button emptied.
        let typed = NSPredicate(format: "value == %@", word)
        var holds = false
        for attempt in 0..<3 where !holds {
            if attempt > 0 { clear(field) }
            field.typeText(word)
            holds = field.wait(until: typed, timeout: MdocUITest.timeout)
        }
        XCTAssertTrue(holds, "the field holds \(field.value ?? "")")
    }

    /// Empties a search field by its clear button and waits until it
    /// shows its placeholder alone.
    @MainActor
    static func clear(_ field: XCUIElement) {
        let clear = field.buttons.firstMatch
        if clear.exists { clear.tap() }
        let empty = NSPredicate(format: "value == nil OR value == '' OR value == %@", field.placeholderValue ?? "")
        XCTAssertTrue(field.wait(until: empty, timeout: MdocUITest.timeout), "the field holds \(field.value ?? "")")
    }

    /// Closes the open title menu with a tap beside it, in the text's
    /// margin: a tap lower down can reach the bottom bar through the menu,
    /// as one on Replace 1 did (#1255).
    @MainActor
    static func closeMenu(_ app: XCUIApplication) {
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.03, dy: 0.6)).tap()
    }

    /// Closes the Identities drawer by its sliver; on iPad, where the list
    /// stands beside the text, nothing.
    @MainActor
    static func closeIdentities(_ app: XCUIApplication) {
        let close = app.buttons["Close Identities"].firstMatch
        if close.exists { close.tap() }
        _ = close.waitForNonExistence(timeout: 5)
    }
}

/// Table editing in live preview (ADR 0109, 0110): the steps
/// SurveyUITests' table screens take. A tap on a drawn cell puts the
/// caret there and typing goes into that cell.
enum TableEditingUITests {
    /// Opens the Markdown fixture in edit mode in live preview, the
    /// keyboard hidden so its table shows, and taps the cell holding
    /// `cell`: the caret goes in it and the keyboard comes up.
    @MainActor
    static func editCell(_ cell: String) -> (XCUIApplication, XCUIElement) {
        let app = XCUIApplication()
        app.launchArguments = ["-mdoc-ui-testing"]
        app.launchEnvironment["MDOC_SEED_FILE"] = MdocUITest.repo.appendingPathComponent(MdocUITest.markdownFixture).path
        app.launch()
        let row = MdocUITest.documentRow(app, title: MdocUITest.markdownTitle)
        XCTAssertTrue(row.waitForExistence(timeout: 120))
        row.tap()
        XCTAssertTrue(app.textViews["document-text"].waitForExistence(timeout: 30))
        let edit = app.buttons["edit-button"]
        XCTAssertTrue(edit.waitForExistence(timeout: 30))
        edit.tap()
        // No selection: the keyboard waits for the tap in the cell (ADR 0110).
        XCTAssertTrue(app.buttons["done-editing"].waitForExistence(timeout: MdocUITest.timeout))
        return (app, tapCell(cell, app))
    }

    /// Taps the cell holding `cell` past its text's end, the text dragged
    /// up first while the cell is under a bar: the caret goes to the end
    /// of the cell's text and the keyboard comes up.
    @MainActor
    @discardableResult
    static func tapCell(_ cell: String, _ app: XCUIApplication) -> XCUIElement {
        let target = Self.cell(app, cell)
        // The cells take no touches in edit mode (the grid does): the
        // cell is found, and the grid under it tapped.
        XCTAssertTrue(target.waitForExistence(timeout: 10), "the cell \(cell) shows")
        // While the table is under a bar, the text is dragged up until the
        // cell is clear of the bars.
        let text = app.textViews["document-text"]
        let clear = app.windows.firstMatch.frame.insetBy(dx: 0, dy: 120)
        for _ in 0..<8 where !clear.contains(target.frame) {
            text.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.7))
                .press(forDuration: 0.05, thenDragTo: text.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.45)))
        }
        XCTAssertTrue(app.windows.firstMatch.frame.contains(target.frame), "the cell \(cell) is on screen")
        // Past the text's end: the caret at the end of the cell's text.
        target.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.5)).tap()
        XCTAssertTrue(app.buttons["toolbar-bold"].waitForExistence(timeout: 10), "the keyboard comes back")
        return target
    }

    /// The grid's cell whose text is `text`: a text view of its own.
    @MainActor
    static func cell(_ app: XCUIApplication, _ text: String) -> XCUIElement {
        app.textViews.matching(NSPredicate(format: "value == %@", text)).firstMatch
    }
}

/// A partial import's notice, for SurveyUITests' notice-card screen. A
/// phone's import reads scanned pages rather than skip them, so the notice
/// comes from `MDOC_UI_NOTICE`.
enum NoticeCardUITests {
    /// The notice the import leaves.
    static let notice = "Partial import: pages 2, 5 of 5 require OCR and were skipped."
}
