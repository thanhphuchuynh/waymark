import XCTest

final class LaunchTests: XCTestCase {
    @MainActor
    func testLaunchesWithATempVault() {
        let vault = URL(filePath: NSTemporaryDirectory()).appending(path: UUID().uuidString)
        addTeardownBlock { try? FileManager.default.removeItem(at: vault) }
        let app = XCUIApplication()
        app.launchArguments = ["--data-dir", vault.path, "-didStart", "YES"]
        app.launch()

        XCTAssertTrue(app.navigationBars["Waymark"].waitForExistence(timeout: 10))
        // The simulator shares this filesystem: files here mean the app opened this vault.
        let opened = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            (try? FileManager.default.contentsOfDirectory(atPath: vault.path))?.isEmpty == false
        }, object: nil)
        XCTAssertEqual(XCTWaiter().wait(for: [opened], timeout: 10), .completed)
    }
}
