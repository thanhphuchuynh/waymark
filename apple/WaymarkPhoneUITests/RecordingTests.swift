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
    private func openTalk(before: String = "", after: String = "\nafter", fakeRecorder: Bool = false) async throws -> XCUIApplication {
        continueAfterFailure = false
        let vault = URL(filePath: NSTemporaryDirectory()).appending(path: UUID().uuidString)
        addTeardownBlock { try? FileManager.default.removeItem(at: vault) }
        try await seed(vault, before: before, after: after)
        let app = XCUIApplication()
        app.launchArguments = ["--data-dir", vault.path, "-didStart", "YES"] + (fakeRecorder ? ["-fakeRecorder"] : [])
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

    // MARK: Recording (DEBUG -fakeRecorder: a tone and made-up words, never the microphone)

    /// A note "Plan" with two lines of text, open, the fake recorder in place of the microphone.
    private func openPlan() async throws -> XCUIApplication {
        continueAfterFailure = false
        let vault = URL(filePath: NSTemporaryDirectory()).appending(path: UUID().uuidString)
        addTeardownBlock { try? FileManager.default.removeItem(at: vault) }
        try await seedPlan(vault)
        let app = XCUIApplication()
        app.launchArguments = ["--data-dir", vault.path, "-didStart", "YES", "-fakeRecorder"]
        app.launch()
        app.staticTexts["Inbox"].tap()
        app.staticTexts["Plan"].firstMatch.tap()
        XCTAssertTrue(app.textViews["body"].waitForExistence(timeout: 10))
        return app
    }

    /// Its own function: the store lets go of the vault only when it's gone.
    private func seedPlan(_ vault: URL) async throws {
        let store = try VaultStore(dataDir: vault, keychain: false, listener: Silent())
        try await store.run { s in
            let id = try s.createNote(notebookId: nil).id
            _ = try s.setTitle(id: id, title: "Plan")
            _ = try s.applyEdit(id: id, edits: [TextEdit(from: 0, to: 0, insert: "first line\nsecond line")], baseVersion: nil)
            _ = s.saveNow()
        }
        store.shutdown()
    }

    /// Record from the formatting bar; returns once the sheet says it's recording.
    private func record(_ app: XCUIApplication, seconds: UInt32) {
        // Below the text: the caret goes to the end (a plain tap() lands it at the start).
        app.textViews["body"].coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.8)).tap()
        let record = app.buttons["Record"]
        XCTAssertTrue(record.waitForExistence(timeout: 5))
        record.tap()
        let status = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Recording… · Transcribing on this iPhone'")).firstMatch
        XCTAssertTrue(status.waitForExistence(timeout: 10))
        XCTAssertTrue(app.buttons["Stop"].isHittable)
        sleep(seconds)
    }

    func testRecordStopInsertsCard() async throws {
        let app = try await openPlan()
        record(app, seconds: 2)
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "recording sheet"
        shot.lifetime = .keepAlways
        add(shot)
        app.buttons["Stop"].tap()
        // The card, with its transcript's first line.
        XCTAssertTrue(app.buttons["Hello from the fake recorder."].waitForExistence(timeout: 10))
        let body = app.textViews["body"].value as? String ?? ""
        // The tap below the text put the caret at the end: the card is there, on its own line.
        XCTAssertNotNil(body.wholeMatch(of: /first line\nsecond line\n!\[Recording [^\]]*\]\(wm-audio:\/\/[0-9a-f]{64}\)\n?/), body)
    }

    func testPlaybackHighlightsWord() async throws {
        let app = try await openPlan()
        record(app, seconds: 4)
        app.buttons["Stop"].tap()
        let line = app.buttons["Hello from the fake recorder."]
        XCTAssertTrue(line.waitForExistence(timeout: 10))
        let before = app.textViews["body"].value as? String
        line.tap()   // the card opens playback

        XCTAssertTrue(app.buttons["Back 15 seconds"].waitForExistence(timeout: 5))
        for name in ["Back 15 seconds", "Forward 15 seconds", "Speed", "Copy Transcript", "Insert into Note"] {
            let b = app.buttons[name]
            XCTAssertTrue(b.exists, name)
            XCTAssertGreaterThanOrEqual(b.frame.height, 43.5, name)
            XCTAssertGreaterThanOrEqual(b.frame.width, 43.5, name)
        }
        XCTAssertEqual(app.textViews["body"].value as? String, before)   // the tap didn't edit the note
        let toggle = app.buttons.matching(identifier: "playbackToggle").firstMatch
        toggle.tap()
        // Half a second a word: the highlight moves on from "Hello".
        let moved = app.staticTexts.matching(NSPredicate(format: "value BEGINSWITH 'Speaking: ' AND value != 'Speaking: Hello'")).firstMatch
        XCTAssertTrue(moved.waitForExistence(timeout: 8))
        toggle.tap()   // pause: the time stays where a tap puts it
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "playback"
        shot.lifetime = .keepAlways
        add(shot)
        // A word moves playback there ("made", the 9th word, at 4 s).
        app.staticTexts["These words are made up."].coordinate(withNormalizedOffset: CGVector(dx: 0.72, dy: 0.5)).tap()
        XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "value == 'Speaking: made'")).firstMatch.waitForExistence(timeout: 5))
        // Back 15 seconds: the start.
        app.buttons["Back 15 seconds"].tap()
        XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "value == 'Speaking: Hello'")).firstMatch.waitForExistence(timeout: 5))
    }

    /// Playing would take the microphone's audio session, and playback can't show over the
    /// recording sheet: neither happens while recording, nor afterwards from a tap made then.
    func testCardsDontPlayWhileRecording() async throws {
        let app = try await openTalk(fakeRecorder: true)
        XCTAssertTrue(app.buttons["Play"].waitForExistence(timeout: 10))
        record(app, seconds: 1)
        XCTAssertFalse(app.buttons["Play"].firstMatch.isEnabled)
        app.buttons["Memo"].tap()   // the card's details would open playback
        app.buttons["Stop"].tap()
        XCTAssertTrue(app.buttons["Hello from the fake recorder."].waitForExistence(timeout: 10))
        sleep(1)
        XCTAssertFalse(app.buttons["Back 15 seconds"].exists)
        XCTAssertTrue(app.buttons["Play"].firstMatch.isEnabled)
    }

    func testInterruptionKeepsAudio() async throws {
        let app = try await openPlan()
        record(app, seconds: 2)
        app.buttons["Simulate Interruption"].tap()   // DEBUG: a call that doesn't hand the microphone back
        // Said on the sheet, where the recording was.
        let why = app.staticTexts["Recording stopped: a call or another app took the microphone. What was recorded is saved in the note."]
        XCTAssertTrue(why.waitForExistence(timeout: 10))
        app.buttons["OK"].tap()
        XCTAssertTrue(app.buttons["Hello from the fake recorder."].waitForExistence(timeout: 10))
        XCTAssertTrue((app.textViews["body"].value as? String ?? "").contains("wm-audio://"))
    }
}
