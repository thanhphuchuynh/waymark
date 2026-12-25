import WaymarkKit
import XCTest

private final class Silent: SessionListener {
    func noteChanged(id: String, source: ChangeSource) {}
    func notesChanged() {}
    func syncStatusChanged(status: SyncState) {}
}

@MainActor
final class LockedNoteTests: XCTestCase {
    private var vault: URL!

    override func setUp() async throws {
        continueAfterFailure = false
        vault = URL(filePath: NSTemporaryDirectory()).appending(path: UUID().uuidString)
        let dir = vault!
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }
    }

    private func launch(_ extra: [String] = []) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--data-dir", vault.path, "-didStart", "YES"] + extra
        app.launch()
        XCTAssertTrue(app.navigationBars["Waymark"].waitForExistence(timeout: 30))
        return app
    }

    private func screenshot(_ app: XCUIApplication, _ name: String) {
        let a = XCTAttachment(screenshot: app.screenshot())
        a.name = name
        a.lifetime = .keepAlways
        add(a)
    }

    private func more(_ app: XCUIApplication, _ item: String) {
        app.buttons["More"].tap()
        let button = app.buttons[item]
        XCTAssertTrue(button.waitForExistence(timeout: 5), item)
        button.tap()
    }

    /// A new note "Secret", locked with a new lock password, the key still held: the note shows.
    private func unlockedLockedNote(_ app: XCUIApplication) {
        app.buttons["New Note"].firstMatch.tap()
        let title = app.textFields["title"]
        XCTAssertTrue(title.waitForExistence(timeout: 5))
        title.typeText("Secret")
        app.textViews["body"].tap()
        app.textViews["body"].typeText("hidden words")

        more(app, "Lock Note")
        XCTAssertTrue(app.staticTexts["Set Lock Password"].waitForExistence(timeout: 15))
        XCTAssertTrue(app.staticTexts["Waymark can't open locked notes without the lock password or the recovery key."].exists)
        app.secureTextFields["Password"].tap()
        app.secureTextFields["Password"].typeText("correct horse")
        app.secureTextFields["Verify"].tap()
        app.secureTextFields["Verify"].typeText("correct horse")
        screenshot(app, "set lock password")
        app.buttons["Set"].tap()
        XCTAssertTrue(app.staticTexts["Your lock recovery key"].waitForExistence(timeout: 30))
        XCTAssertTrue(app.staticTexts["Save it somewhere safe. It is shown only once."].exists)
        app.buttons["Done"].tap()

        // Locked, but the key is held: the note stays open until Lock Now.
        XCTAssertTrue(app.textViews["body"].waitForExistence(timeout: 5))
    }

    /// The same, then Lock Now: its placeholder shows.
    private func lockedNote(_ app: XCUIApplication) {
        unlockedLockedNote(app)
        more(app, "Lock Now")
        XCTAssertTrue(app.staticTexts["This note is locked"].waitForExistence(timeout: 10))
        XCTAssertFalse(app.textViews["body"].exists)
    }

    func testLockNoteShowsPlaceholderAfterLockNow() {
        let app = launch()
        lockedNote(app)
        screenshot(app, "locked note")
        // Back in the list: the row has the lock and no text.
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(app.images["Locked"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.staticTexts["hidden words"].exists)
    }

    func testFakeFaceIDUnlocks() {
        let app = launch(["-fakeBiometrics", "YES"])
        lockedNote(app)
        let faceID = app.buttons["Use Face ID"]
        XCTAssertTrue(faceID.exists)
        faceID.tap()
        XCTAssertTrue(app.textViews["body"].waitForExistence(timeout: 10))
        XCTAssertEqual(app.textViews["body"].value as? String, "hidden words")
    }

    func testWrongPasswordStaysLocked() {
        let app = launch(["-fakeBiometrics", "NO"])
        lockedNote(app)
        app.buttons["Use Face ID"].tap()   // the fake says no
        XCTAssertTrue(app.staticTexts["This note is locked"].waitForExistence(timeout: 5))
        app.buttons["Use Lock Password…"].tap()
        let password = app.secureTextFields["Password"]
        XCTAssertTrue(password.waitForExistence(timeout: 5))
        password.tap()
        password.typeText("wrong password")
        app.buttons["Unlock"].tap()
        XCTAssertTrue(app.staticTexts["Wrong lock password"].waitForExistence(timeout: 30))
        screenshot(app, "wrong password")
        app.buttons["Cancel"].tap()
        XCTAssertTrue(app.staticTexts["This note is locked"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.textViews["body"].exists)
    }

    /// Leaving the app (Notification Center pulled down makes it inactive) covers the open
    /// locked note at once, before iOS can take its snapshot; back in the background it locks.
    func testLeavingCoversAnOpenLockedNote() {
        let app = launch()
        unlockedLockedNote(app)
        let cover = app.otherElements["privacy-cover"]
        XCTAssertFalse(cover.exists)
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.001))
            .press(forDuration: 0.1, thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.7)))
        XCTAssertTrue(cover.waitForExistence(timeout: 5))
        XCUIDevice.shared.press(.home)   // closes Notification Center
        if !inBackground(app, within: 3) { XCUIDevice.shared.press(.home) }
        XCTAssertTrue(inBackground(app, within: 10))
        app.activate()
        XCTAssertTrue(app.staticTexts["This note is locked"].waitForExistence(timeout: 10))
        XCTAssertFalse(cover.exists)
    }

    /// The lock recovery key is in a sheet, above the window's cover: the sheet has its own.
    func testLeavingCoversTheRecoveryKeySheet() {
        let app = launch()
        app.buttons["New Note"].firstMatch.tap()
        XCTAssertTrue(app.textFields["title"].waitForExistence(timeout: 5))
        more(app, "Lock Note")
        XCTAssertTrue(app.staticTexts["Set Lock Password"].waitForExistence(timeout: 15))
        app.secureTextFields["Password"].tap()
        app.secureTextFields["Password"].typeText("correct horse")
        app.secureTextFields["Verify"].tap()
        app.secureTextFields["Verify"].typeText("correct horse")
        app.buttons["Set"].tap()
        XCTAssertTrue(app.staticTexts["Your lock recovery key"].waitForExistence(timeout: 30))
        let cover = app.otherElements["privacy-cover"]
        XCTAssertFalse(cover.exists)
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.001))
            .press(forDuration: 0.1, thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.7)))
        XCTAssertTrue(cover.waitForExistence(timeout: 5))
        // The window's cover is listed too, under the sheet: the sheet's must be there as well.
        let covers = app.otherElements.matching(identifier: "privacy-cover")
        let two = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in covers.count >= 2 }, object: nil)
        XCTAssertEqual(XCTWaiter().wait(for: [two], timeout: 5), .completed, "the sheet has its own cover")
        XCTAssertFalse(app.staticTexts["Your lock recovery key"].isHittable)
        screenshot(app, "recovery key covered")
        XCUIDevice.shared.press(.home)   // closes Notification Center
    }

    /// Running in the background (its save task) or already suspended.
    private func inBackground(_ app: XCUIApplication, within seconds: TimeInterval) -> Bool {
        let gone = NSPredicate { _, _ in [.runningBackground, .runningBackgroundSuspended].contains(app.state) }
        return XCTWaiter().wait(for: [XCTNSPredicateExpectation(predicate: gone, object: nil)], timeout: seconds) == .completed
    }

    func testNewNotebookInPersonalIsPersonal() {
        let app = launch()
        app.collectionViews.buttons["New Notebook"].tap()
        let name = app.alerts.textFields["Name"]
        XCTAssertTrue(name.waitForExistence(timeout: 5))
        name.typeText("Journal")
        app.alerts.buttons["Create"].tap()
        let journal = app.staticTexts["Journal"]
        XCTAssertTrue(journal.waitForExistence(timeout: 5))
        XCTAssertLessThan(app.staticTexts["PERSONAL"].frame.minY, journal.frame.minY)
        XCTAssertFalse(app.staticTexts["NOTEBOOKS"].exists)   // the only notebook is a Personal one
    }

    /// A personal notebook "Diary" and a work one "Work". In its own function: the vault stays
    /// in use until the store is gone, not just shut down.
    private func seedNotebooks() async throws {
        let store = try VaultStore(dataDir: vault, keychain: false, listener: Silent())
        try await store.run { s in
            let diary = try s.createNotebook(name: "Diary", parent: nil)
            try s.setNotebookPersonal(id: diary, personal: true)
            _ = try s.createNotebook(name: "Work", parent: nil)
            _ = s.saveNow()
        }
        store.shutdown()
    }

    func testPersonalSectionListsNotebook() async throws {
        try await seedNotebooks()
        let app = launch()
        let personal = app.staticTexts["PERSONAL"], notebooks = app.staticTexts["NOTEBOOKS"]   // headers show in capitals
        let diary = app.staticTexts["Diary"], work = app.staticTexts["Work"]
        XCTAssertTrue(diary.waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Agents can't see Personal"].exists)
        XCTAssertLessThan(personal.frame.minY, diary.frame.minY)
        XCTAssertLessThan(diary.frame.minY, notebooks.frame.minY)
        XCTAssertLessThan(notebooks.frame.minY, work.frame.minY)
        screenshot(app, "personal section")
    }
}
