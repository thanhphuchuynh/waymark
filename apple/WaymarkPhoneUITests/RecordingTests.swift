import WaymarkKit
import XCTest

private final class Silent: SessionListener {
    func noteChanged(id: String, source: ChangeSource) {}
    func notesChanged() {}
    func syncStatusChanged(status: SyncState) {}
}

@MainActor
final class RecordingTests: XCTestCase {
    /// A note "Talk" holding a 30 s silent WAV, written before the app opens the vault.
    private func seed(_ vault: URL, before: String = "", after: String = "\nafter") async throws {
        let store = try VaultStore(dataDir: vault, keychain: false, listener: Silent())
        let rate: UInt32 = 8000, bytes = rate * 2 * 30
        func le<T: FixedWidthInteger>(_ v: T) -> Data { withUnsafeBytes(of: v.littleEndian) { Data($0) } }
        var wav = Data("RIFF".utf8) + le(36 + bytes) + Data("WAVEfmt ".utf8)
        wav += le(UInt32(16)) + le(UInt16(1)) + le(UInt16(1)) + le(rate) + le(rate * 2) + le(UInt16(2)) + le(UInt16(16))
        wav += Data("data".utf8) + le(bytes) + Data(count: Int(bytes))
        try await store.run { [wav] s in
            let hash = try s.addMedia(bytes: wav).hash
            let id = try s.createNote(notebookId: nil).id
            _ = try s.setTitle(id: id, title: "Talk")
            _ = try s.applyEdit(id: id, edits: [TextEdit(from: 0, to: 0, insert: "\(before)![Memo](wm-audio://\(hash))\(after)")],
                                baseVersion: nil)
            _ = s.saveNow()
        }
        store.shutdown()
    }

    /// The app on a fresh vault seeded with the note, the note open.
    private func openTalk(before: String = "", after: String = "\nafter") async throws -> XCUIApplication {
        continueAfterFailure = false
        let vault = URL(filePath: NSTemporaryDirectory()).appending(path: UUID().uuidString)
        addTeardownBlock { try? FileManager.default.removeItem(at: vault) }
        try await seed(vault, before: before, after: after)
        let app = XCUIApplication()
        app.launchArguments = ["--data-dir", vault.path, "-didStart", "YES"]
        app.launch()
        app.staticTexts["Inbox"].tap()
        app.staticTexts["Talk"].firstMatch.tap()
        return app
    }

    func testRecordingCardShowsAndPlays() async throws {
        let app = try await openTalk()

        let play = app.buttons["Play"]
        XCTAssertTrue(play.waitForExistence(timeout: 10))
        XCTAssertGreaterThanOrEqual(play.frame.height, 44)
        XCTAssertEqual(play.value as? String, "Memo, 0:30")
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "recording card"
        shot.lifetime = .keepAlways
        add(shot)
        play.tap()
        XCTAssertTrue(app.buttons["Pause"].waitForExistence(timeout: 5))
        app.buttons["Pause"].tap()
        XCTAssertTrue(app.buttons["Play"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.keyboards.firstMatch.exists)   // the card's taps aren't the editor's
    }

    /// An imported note ends at its last character: the card below it is still in the document.
    func testCardUnderTheLastLineCanBeScrolledTo() async throws {
        let app = try await openTalk(before: String(repeating: "line\n", count: 60), after: "")
        let text = app.textViews["body"]
        XCTAssertTrue(text.waitForExistence(timeout: 10))
        for _ in 0..<6 { text.swipeUp(velocity: .fast) }
        let play = app.buttons["Play"]
        XCTAssertTrue(play.waitForExistence(timeout: 5))
        sleep(2)   // the scroll settles
        XCTAssertLessThanOrEqual(play.frame.maxY, text.frame.maxY)
        XCTAssertTrue(play.isHittable)
    }
}
