import XCTest

final class GraffitoUITests: XCTestCase {
    func testBridgeRoundTrip() throws {
        let app = XCUIApplication()
        app.launch()

        let counter = app.staticTexts["counterLabel"]
        XCTAssertTrue(counter.waitForExistence(timeout: 10))
        XCTAssertEqual(counter.label, "0")

        app.buttons["incrementButton"].tap()
        XCTAssertTrue(waitForLabel(counter, "1"), "counter stuck at \(counter.label)")

        let field = app.textFields["importField"]
        field.tap()
        // Standard BIP-39 test vector (public, holds no funds).
        field.typeText("abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about")

        let format = app.staticTexts["formatLabel"]
        XCTAssertTrue(waitForLabel(format, "mnemonic"), "format label is \(format.label)")

        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "spike"
        shot.lifetime = .keepAlways
        add(shot)
    }

    private func waitForLabel(_ element: XCUIElement, _ value: String) -> Bool {
        let predicate = NSPredicate(format: "label == %@", value)
        let exp = XCTNSPredicateExpectation(predicate: predicate, object: element)
        return XCTWaiter().wait(for: [exp], timeout: 10) == .completed
    }
}
