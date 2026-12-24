import WaymarkKit
import XCTest

private final class Silent: SessionListener {
    func noteChanged(id: String, source: ChangeSource) {}
    func notesChanged() {}
    func syncStatusChanged(status: SyncState) {}
}

@MainActor
final class ReminderTests: XCTestCase {
    /// A note `title` in Inbox, written before the app opens the vault; `then` sets more on it.
    private func seed(_ vault: URL, _ title: String, then: @escaping @Sendable (Session, String) throws -> Void = { _, _ in }) async throws {
        let store = try VaultStore(dataDir: vault, keychain: false, listener: Silent())
        try await store.run { s in
            let id = try s.createNote(notebookId: nil).id
            _ = try s.setTitle(id: id, title: title)
            try then(s, id)
            _ = s.saveNow()
        }
        store.shutdown()
    }

    private func launch(_ vault: URL, fake: Bool = true) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--data-dir", vault.path, "-didStart", "YES"] + (fake ? ["-fakeNotifications"] : [])
        app.launch()
        XCTAssertTrue(app.navigationBars["Waymark"].waitForExistence(timeout: 10))
        return app
    }

    private func newVault() -> URL {
        continueAfterFailure = false
        let vault = URL(filePath: NSTemporaryDirectory()).appending(path: UUID().uuidString)
        addTeardownBlock { try? FileManager.default.removeItem(at: vault) }
        return vault
    }

    private func back(_ app: XCUIApplication) { app.navigationBars.buttons.element(boundBy: 0).tap() }

    private func header(_ app: XCUIApplication, _ title: String) -> XCUIElement {
        app.staticTexts.matching(NSPredicate(format: "label ==[c] %@", title)).firstMatch
    }

    /// Opens the note from Inbox and sets a reminder for Tomorrow through More › Remind Me….
    private func remindTomorrow(_ app: XCUIApplication, _ title: String) {
        app.staticTexts["Inbox"].tap()
        app.staticTexts[title].firstMatch.tap()
        app.buttons["More"].tap()
        app.buttons["Remind Me…"].tap()
        let tomorrow = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Tomorrow'")).firstMatch
        XCTAssertTrue(tomorrow.waitForExistence(timeout: 5))
        tomorrow.tap()
        let set = app.buttons["Set Reminder"]
        XCTAssertGreaterThanOrEqual(set.frame.height, 44)
        set.tap()
    }

    func testSetReminderShowsChipAndList() async throws {
        let vault = newVault()
        try await seed(vault, "Call Anna")
        let app = launch(vault)

        remindTomorrow(app, "Call Anna")
        XCTAssertTrue(app.buttons["Remove reminder"].waitForExistence(timeout: 5))
        XCTAssertGreaterThanOrEqual(app.buttons["Remove reminder"].frame.height, 44)

        back(app)
        back(app)
        app.staticTexts["Reminders"].tap()
        XCTAssertTrue(header(app, "Upcoming").waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Call Anna"].firstMatch.exists)

        let requests = app.staticTexts["reminder-requests"]
        let one = NSPredicate(format: "label BEGINSWITH 'reminder.' AND NOT (label CONTAINS ',')")
        await fulfillment(of: [expectation(for: one, evaluatedWith: requests)], timeout: 5)
    }

    func testSwipeDoneRemovesOneOff() async throws {
        let vault = newVault()
        let f = DateFormatter()
        f.dateFormat = "yyyy-MM-dd'T'HH:mm"
        let yesterday = f.string(from: Date.now.addingTimeInterval(-86_400))
        let zone = TimeZone.current.identifier
        try await seed(vault, "Pay rent") { s, id in
            _ = try s.setReminder(id: id, at: yesterday, zone: zone, repeat: .none, message: nil)
        }
        let app = launch(vault)

        app.staticTexts["Reminders"].tap()
        XCTAssertTrue(header(app, "Overdue").waitForExistence(timeout: 5))
        app.cells.containing(.staticText, identifier: "Pay rent").firstMatch.swipeRight()
        app.buttons["Done"].tap()
        XCTAssertTrue(app.staticTexts["Pay rent"].waitForNonExistence(timeout: 5))
    }

    func testDueDateGroupsActiveList() async throws {
        let vault = newVault()
        try await seed(vault, "Report") { s, id in _ = try s.setStatus(id: id, status: .active) }
        let app = launch(vault)

        app.staticTexts["Inbox"].tap()
        app.staticTexts["Report"].firstMatch.tap()
        app.buttons["More"].tap()
        app.buttons["Due Date…"].tap()
        let set = app.buttons["Set Due Date"]   // the date starts at today
        XCTAssertTrue(set.waitForExistence(timeout: 5))
        XCTAssertGreaterThanOrEqual(set.frame.height, 44)
        set.tap()
        XCTAssertTrue(set.waitForNonExistence(timeout: 5))

        back(app)
        back(app)
        app.staticTexts["Active"].tap()
        app.buttons["Sort"].tap()
        app.buttons["Group by Due Date"].tap()
        XCTAssertTrue(header(app, "Today").waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Report"].firstMatch.exists)
    }

    /// The real notification center, on the fresh simulator `phone-test.sh` makes.
    func testFirstReminderAsksPermission() async throws {
        let vault = newVault()
        try await seed(vault, "Water plants")
        let app = launch(vault, fake: false)
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

        sleep(2)
        XCTAssertFalse(springboard.alerts.firstMatch.exists, "no permission alert at launch")

        remindTomorrow(app, "Water plants")
        let allow = springboard.alerts.firstMatch.buttons["Allow"]
        XCTAssertTrue(allow.waitForExistence(timeout: 10))
        allow.tap()
        XCTAssertTrue(app.buttons["Remove reminder"].waitForExistence(timeout: 5))
    }

    /// A one-off reminder this far from now, as the core stores it.
    private static func local(_ offset: TimeInterval) -> String {
        let f = DateFormatter()
        f.dateFormat = "yyyy-MM-dd'T'HH:mm"
        return f.string(from: Date.now.addingTimeInterval(offset))
    }

    func testNoteChipsAreFingerSized() async throws {
        let vault = newVault()
        let at = Self.local(86_400), zone = TimeZone.current.identifier
        try await seed(vault, "Dentist") { s, id in
            _ = try s.setReminder(id: id, at: at, zone: zone, repeat: .none, message: nil)
            _ = try s.setDue(id: id, due: "2030-01-02", remind: false)
        }
        let app = launch(vault)
        app.staticTexts["Inbox"].tap()
        app.staticTexts["Dentist"].firstMatch.tap()
        for chip in [app.otherElements["reminder-chip"], app.otherElements["due-chip"]] {
            XCTAssertTrue(chip.waitForExistence(timeout: 5))
            XCTAssertGreaterThanOrEqual(chip.frame.height, 44)
            XCTAssertGreaterThanOrEqual(chip.frame.width, 44)
        }
        app.otherElements["due-chip"].tap()
        XCTAssertTrue(app.buttons["Set Due Date"].waitForExistence(timeout: 5))
    }

    func testTrashedNoteDueChipIsReadOnly() async throws {
        let vault = newVault()
        try await seed(vault, "Old plan") { s, id in
            _ = try s.setDue(id: id, due: "2030-01-02", remind: false)
            _ = try s.trashNote(id: id)
        }
        let app = launch(vault)
        app.staticTexts["Trash"].tap()
        app.staticTexts["Old plan"].firstMatch.tap()
        let chip = app.otherElements["due-chip"]
        XCTAssertTrue(chip.waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Remove due date"].exists)
        chip.tap()
        XCTAssertFalse(app.buttons["Set Due Date"].waitForExistence(timeout: 2))
    }

    func testRemindersRowsShowTheNotebook() async throws {
        let vault = newVault()
        let at = Self.local(86_400), zone = TimeZone.current.identifier
        try await seed(vault, "Ship it") { s, id in
            let book = try s.createNotebook(name: "Work", parent: nil)
            _ = try s.setNotebook(id: id, notebookId: book)
            _ = try s.setReminder(id: id, at: at, zone: zone, repeat: .none, message: nil)
        }
        try await seed(vault, "Loose end") { s, id in
            _ = try s.setReminder(id: id, at: at, zone: zone, repeat: .none, message: nil)
        }
        let app = launch(vault)
        app.staticTexts["Reminders"].tap()
        let work = app.cells.containing(.staticText, identifier: "Ship it").firstMatch
        XCTAssertTrue(work.waitForExistence(timeout: 5))
        XCTAssertTrue(work.staticTexts["Work"].exists)
        XCTAssertTrue(app.cells.containing(.staticText, identifier: "Loose end").firstMatch.staticTexts["Inbox"].exists)
    }
}
