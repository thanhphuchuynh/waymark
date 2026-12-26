import Foundation
import Testing
import WebKit
@testable import WaymarkKit

private let password = "correct horse"
private let png = Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==")!

/// A library on a temp vault with fake biometrics and an in-memory keychain.
@MainActor
private func lockLibrary(_ gate: FakeBiometricGate = FakeBiometricGate(available: true, result: true),
                         keychain: MemoryLockKeychain = MemoryLockKeychain(),
                         notifications: FakeNotificationCenter = FakeNotificationCenter(auth: .allowed),
                         dir: URL = tempVault()) async -> Library {
    let lib = Library(defaults: suite(), notifications: notifications, biometrics: gate, lockKeychain: keychain)
    lib.reminders.start()
    await lib.open(dataDir: dir, keychain: false)
    return lib
}

/// Sets the lock up and locks one note (keys stay held).
@MainActor
private func lockedNote(_ lib: Library, body: String = "secret words") async throws -> (Browser, String) {
    let b = Browser(library: lib)
    await b.createNote()
    await b.setTitle("Diary")
    await b.edit(text: body)
    let id = try #require(b.selectedNoteId)
    if !lib.lock.setUp { _ = try await lib.setUpLock(password: password, hint: nil, vaultRecoveryKey: nil) }
    try await lib.lockNote(id)
    return (b, id)
}

@MainActor private func isRefused(_ lib: Library, _ id: String) async -> Bool {
    do { _ = try await body(lib, id); return false } catch WaymarkError.NoteLocked { return true } catch { return false }
}

@MainActor @Suite struct LockTests {
    @Test func setUpLockSavesKeyWhenTouchIDOn() async throws {
        let keychain = MemoryLockKeychain()
        let lib = await lockLibrary(keychain: keychain)
        await lib.setTouchID(true)
        let recovery = try await lib.setUpLock(password: password, hint: "a horse", vaultRecoveryKey: nil)
        #expect(recovery != nil && lib.lock.setUp && lib.lock.unlocked)
        let id = try #require(lib.lock.keys.first?.keyId)
        #expect(keychain.load(id: id)?.count == 32)
        await lib.setTouchID(false)
        #expect(!lib.useTouchID && keychain.load(id: id) == nil)
        await lib.setTouchID(true)
        #expect(keychain.load(id: id)?.count == 32)
    }

    @Test func biometricUnlockOpensNotes() async throws {
        let gate = FakeBiometricGate(available: true, result: true)
        let lib = await lockLibrary(gate)
        await lib.setTouchID(true)
        let (_, id) = try await lockedNote(lib)
        await lib.lockNow()
        #expect(await lib.unlockWithBiometrics())
        #expect(lib.lock.unlocked && gate.calls == 1)
        #expect(try await body(lib, id) == "secret words")
    }

    @Test func passwordUnlockSavesKeys() async throws {
        let keychain = MemoryLockKeychain()
        let lib = await lockLibrary(keychain: keychain)
        _ = try await lockedNote(lib)   // Touch ID off: nothing saved
        let id = try #require(lib.lock.keys.first?.keyId)
        #expect(keychain.load(id: id) == nil)
        await lib.lockNow()
        await lib.setTouchID(true)
        await #expect(throws: WaymarkError.self) { try await lib.unlock(password: "wrong password") }
        #expect(keychain.load(id: id) == nil && !lib.lock.unlocked)
        try await lib.unlock(password: password)
        #expect(lib.lock.unlocked && keychain.load(id: id) != nil)
    }

    @Test func biometricOffNeverPrompts() async throws {
        let gate = FakeBiometricGate(available: true, result: true)
        let lib = await lockLibrary(gate)
        _ = try await lockedNote(lib)
        await lib.lockNow()
        #expect(!(await lib.unlockWithBiometrics()))
        await lib.setTouchID(true)   // locked, so no key is saved
        #expect(!(await lib.unlockWithBiometrics()))
        #expect(gate.calls == 0)
    }

    @Test func staleKeychainKeyIsDroppedAndFallsBack() async throws {
        let keychain = MemoryLockKeychain()
        let lib = await lockLibrary(keychain: keychain)
        await lib.setTouchID(true)
        _ = try await lockedNote(lib)
        await lib.lockNow()
        let id = try #require(lib.lock.keys.first?.keyId)
        try keychain.save(Data((0..<32).map { _ in UInt8.random(in: 0...255) }), id: id)
        #expect(!(await lib.unlockWithBiometrics()))
        #expect(keychain.load(id: id) == nil && !lib.lock.unlocked)
    }

    @Test func lockNowRefreshesState() async throws {
        let lib = await lockLibrary()
        let (b, id) = try await lockedNote(lib)
        lib.imageCache.setObject(png as NSData, forKey: "cached")
        b.type(text: "secret words and more", in: id)   // still queued as the lock fires
        await lib.lockNow()
        #expect(!lib.lock.unlocked && lib.lastError == nil)
        #expect(lib.imageCache.object(forKey: "cached") == nil)
        #expect(await isRefused(lib, id))
        try await lib.unlock(password: password)
        #expect(try await body(lib, id) == "secret words and more")
        try await lib.removeLock(id)
        #expect(lib.allNotes.first { $0.meta.id == id }?.meta.locked == false)
    }

    @Test func lockNowDropsPictures() async throws {
        let lib = await lockLibrary()
        let (b, id) = try await lockedNote(lib, body: "$x^2$")
        await b.selectNote(id)
        #expect(b.openNote?.body == "$x^2$")
        let key = Renderer.Key(kind: .inline, source: "x^2", dark: false)
        var view: WKWebView?
        lib.renderer.place = { view = $0 }
        lib.renderer.timeout = .seconds(60)   // the Mac may be busy
        _ = await lib.renderer.render(key)
        #expect(lib.renderer.cached(key) != nil && lib.renderer.drawn == 1)
        weak var made = view
        view = nil
        #expect(made != nil)
        await lib.lockNow()
        #expect(lib.renderer.cached(key) == nil)
        for _ in 0..<200 where made != nil { try await Task.sleep(for: .milliseconds(10)) }
        #expect(made == nil)
    }

    /// The editor holds the note a moment longer than the first drop, and may still ask. With
    /// typing that can't be saved the note even stays open.
    @Test(arguments: [false, true]) func aPictureAskedForAsTheNoteLocksIsDropped(unsaved: Bool) async throws {
        let lib = await lockLibrary()
        let (b, id) = try await lockedNote(lib, body: "$x^2$")
        await b.selectNote(id)
        let key = Renderer.Key(kind: .inline, source: "x^2", dark: false)
        lib.renderer.timeout = .seconds(60)
        var caller: CheckedContinuation<Renderer.Outcome?, Never>?, stillOpen = false
        let editor = Task { await withCheckedContinuation { caller = $0 } }
        while caller == nil { await Task.yield() }
        // Runs after the first drop, before the window closes the note.
        lib.onRefresh = {
            guard let asking = caller, lib.lockedAway.contains(id) else { return }
            (caller, stillOpen) = (nil, b.openNote != nil)
            if unsaved { b.type(text: "$x^2$, typed late", in: id) }
            lib.renderer.ask(key, asking)
        }
        await lib.lockNow()
        #expect(await editor.value == nil)
        #expect(stillOpen && (b.openNote != nil) == unsaved)
        #expect(lib.renderer.cached(key) == nil && lib.renderer.drawn == 0)
    }

    /// What an editor looks at before it asks for a picture again: false before the note is closed.
    @Test func aLockedNoteIsNotReadableAtOnce() async throws {
        let lib = await lockLibrary()
        let (b, id) = try await lockedNote(lib)
        await b.selectNote(id)
        #expect(b.isReadable(id) && !b.isReadable("another"))
        var atTheLock: [Bool] = []
        lib.onRefresh = { if lib.lockedAway.contains(id), b.openNote != nil { atTheLock.append(b.isReadable(id)) } }
        await lib.lockNow()
        #expect(atTheLock.first == false && !b.isReadable(id))
    }

    @Test func idleLockArrivesThroughListener() async throws {
        let lib = await lockLibrary()
        _ = try await lockedNote(lib)
        #expect(lib.lock.unlocked)
        // The runtime's lock reaches the library only through `notesChanged`.
        try await lib.run { try $0.lockNow() }
        for _ in 0..<200 where lib.lock.unlocked { try await Task.sleep(for: .milliseconds(10)) }
        #expect(!lib.lock.unlocked)
    }

    @Test func spotlightSkipsLockedNotes() async throws {
        let lib = await lockLibrary()
        let index = FakeIndex()
        let sync = SpotlightSync(library: lib, index: index, defaults: suite())
        let b = Browser(library: lib)
        await b.createNote(); await b.edit(text: "secret words")
        let id = try #require(b.selectedNoteId)
        await lib.refresh(); await sync.sync()
        #expect(index.items[id] != nil)
        _ = try await lib.setUpLock(password: password, hint: nil, vaultRecoveryKey: nil)
        try await lib.lockNote(id)
        await sync.sync()
        #expect(index.items[id] == nil)
        let fresh = FakeIndex()   // and never indexed, even while unlocked
        await SpotlightSync(library: lib, index: fresh, defaults: suite()).sync()
        #expect(fresh.items[id] == nil)
    }

    @Test func lockedReminderBodyIsLockedNote() async throws {
        let center = FakeNotificationCenter(auth: .allowed)
        let lib = await lockLibrary(notifications: center)
        let b = Browser(library: lib)
        await b.createNote(); await b.setTitle("Diary"); await b.edit(text: "secret words")
        let id = try #require(b.selectedNoteId)
        await lib.setReminder(id: id, at: Date.now.addingTimeInterval(3600), repeat: .none, message: nil)
        #expect(center.requests.values.first?.body == "secret words")
        _ = try await lib.setUpLock(password: password, hint: nil, vaultRecoveryKey: nil)
        try await lib.lockNote(id)
        // The request already pending is replaced, not left with the note's words.
        #expect(center.requests.values.map(\.body) == ["Locked note"])
        #expect(center.requests.values.first?.title == "Diary")
        await lib.setReminder(id: id, at: Date.now.addingTimeInterval(7200), repeat: .none, message: "my own words")
        #expect(center.requests.values.map(\.body) == ["Locked note"])
        try await lib.removeLock(id)
        #expect(center.requests.values.map(\.body) == ["my own words"])
    }

    @Test func recordingRefusedInLockedNote() async throws {
        let lib = await lockLibrary()
        let (_, id) = try await lockedNote(lib)
        let recorder = RecordingModel(library: lib, input: { ToneInput() }, microphoneAllowed: { false }, requestPermission: { false })
        await recorder.start(noteId: id, at: 0, in: "secret words")
        #expect(recorder.state == .idle && recorder.error == lockedRecordMessage)
        let meta = try #require(lib.allNotes.first { $0.meta.id == id }?.meta)
        #expect(!RecordingModel.canRecord(in: meta) && !previewAllowed(meta))
    }

    @Test func pasteIntoLockedNoteLeavesNoPlainImage() async throws {
        let dir = tempVault()
        let lib = await lockLibrary(dir: dir)
        let (b, id) = try await lockedNote(lib)
        #expect(b.selectedNoteId == id)
        let markdown = try await b.addImage(png)
        #expect(markdown.hasPrefix("![](wm-img://"))
        let files = FileManager.default.enumerator(at: dir, includingPropertiesForKeys: nil)?.compactMap { $0 as? URL } ?? []
        #expect(!files.contains { $0.pathExtension == "png" })
        let sealed = files.filter { $0.pathExtension == "locked" }.count
        #expect(files.contains { $0.pathExtension == "locked" && $0.deletingLastPathComponent().lastPathComponent == "media" })
        // A recording isn't an image.
        await #expect(throws: WaymarkError.self) { _ = try await b.addImage(wav(seconds: 0.1)) }
        let after = FileManager.default.enumerator(at: dir, includingPropertiesForKeys: nil)?.compactMap { $0 as? URL } ?? []
        #expect(after.filter { $0.pathExtension == "locked" }.count == sealed)   // refused before it was stored
    }

    /// A library whose recorder is fed a tone, recording into a new note.
    private func recording(_ dir: URL) async throws -> (Library, Browser, String) {
        let lib = await lockLibrary(dir: dir)
        lib.transcriber = FakeTranscriber(availability: .unsupported)
        lib.recorder = RecordingModel(library: lib, input: { ToneInput() }, microphoneAllowed: { true }, requestPermission: { false })
        _ = try await lib.setUpLock(password: password, hint: nil, vaultRecoveryKey: nil)
        let b = Browser(library: lib)
        await b.createNote(); await b.edit(text: "secret words")
        let id = try #require(b.selectedNoteId)
        await lib.recorder.start(noteId: id, at: 0, in: "secret words")
        for _ in 0..<100 where lib.recorder.recorder.elapsed < 0.3 { try await Task.sleep(for: .milliseconds(50)) }
        #expect(lib.recorder.state == .recording)
        return (lib, b, id)
    }

    private func expectSealedRecording(_ lib: Library, _ dir: URL, _ id: String) async throws {
        #expect(lib.allNotes.map(\.meta.id) == [id])   // no new plain note
        #expect(try await body(lib, id).contains("wm-audio://"))
        let files = FileManager.default.enumerator(at: dir, includingPropertiesForKeys: nil)?.compactMap { $0 as? URL } ?? []
        #expect(!files.contains { ["m4a", "caf"].contains($0.pathExtension) })
        #expect(files.contains { $0.pathExtension == "locked" && $0.deletingLastPathComponent().lastPathComponent == "media" })
    }

    @Test func lockNoteDuringARecordingStopsAndSealsIt() async throws {
        let dir = tempVault()
        let (lib, _, id) = try await recording(dir)
        try await lib.lockNote(id)
        #expect(lib.recorder.state == .idle && lib.recorder.error == nil)
        #expect(lib.allNotes.first?.meta.locked == true)
        try await expectSealedRecording(lib, dir, id)
    }

    /// A lock arriving by sync doesn't go through `lockNote`: Stop seals the file.
    @Test func aRecordingOfANoteLockedMeanwhileIsStoredSealed() async throws {
        let dir = tempVault()
        let (lib, _, id) = try await recording(dir)
        _ = try await lib.runNetwork { try $0.lockNote(id: id) }
        await lib.refresh()
        await lib.recorder.stop()
        try await expectSealedRecording(lib, dir, id)
    }

    @Test func lockingDropsTheNotesTextFromTheWindow() async throws {
        let lib = await lockLibrary()
        let (b, id) = try await lockedNote(lib)
        await b.selectNote(id)
        b.type(text: "secret words, edited", in: id)
        await lib.lockNow()
        #expect(b.openNote == nil && b.latestText(for: id) == nil && b.pendingReload == nil)
        #expect(lib.saveError == nil)
        try await lib.unlock(password: password)
        #expect(try await body(lib, id) == "secret words, edited")
    }

    /// The idle lock can win against typing still queued: it is kept, said, and saved at unlock.
    @Test func typingThatCantBeSavedIsKeptThroughALock() async throws {
        let lib = await lockLibrary()
        let (b, id) = try await lockedNote(lib)
        await b.selectNote(id)
        try await lib.run { try $0.lockNow() }
        b.type(text: "secret words, typed late", in: id)
        for _ in 0..<200 where lib.lock.unlocked { try await Task.sleep(for: .milliseconds(10)) }
        await b.flush()
        await lib.refresh()
        await b.flush()
        #expect(b.latestText(for: id) == "secret words, typed late" && lib.saveError != nil)
        await lib.saveNow()   // the core has nothing left to save: this typing is still not
        #expect(lib.saveError != nil)
        try await lib.unlock(password: password)
        await b.flush()
        #expect(try await body(lib, id) == "secret words, typed late")
    }

    private func files(_ dir: URL) -> [URL] {
        FileManager.default.enumerator(at: dir, includingPropertiesForKeys: nil)?.compactMap { $0 as? URL } ?? []
    }

    private func inProgress(_ dir: URL) -> [String] {
        files(dir).filter { $0.deletingLastPathComponent().lastPathComponent == "recordings-in-progress" }.map(\.pathExtension).sorted()
    }

    private func plainAudio(_ dir: URL) -> [URL] {
        files(dir).filter { $0.pathExtension == "m4a" && $0.deletingLastPathComponent().lastPathComponent == "images" }
    }

    @Test func aLockArrivingOnAKeylessDeviceKeepsTheRecordingPendingUntilUnlock() async throws {
        let dir = tempVault()
        let (lib, _, id) = try await recording(dir)
        // As a sync round leaves it: the note locked, no key here.
        _ = try await lib.runNetwork { try $0.lockNote(id: id) }
        try await lib.run { try $0.lockNow() }
        await lib.refresh()

        await lib.recorder.stop()
        #expect(lib.allNotes.map(\.meta.id) == [id] && plainAudio(dir).isEmpty)
        #expect(inProgress(dir) == ["caf", "m4a", "note"])
        #expect(lib.recorder.error?.contains("unlock") == true)

        try await lib.reopen(options: SessionOptions(agentEndpoint: false, autoSync: false, deviceName: nil))
        await lib.recoverRecordings()   // the next launch
        #expect(lib.allNotes.map(\.meta.id) == [id] && plainAudio(dir).isEmpty)
        #expect(inProgress(dir) == ["caf", "m4a", "note"])

        try await lib.unlock(password: password)
        #expect(inProgress(dir).isEmpty)
        try await expectSealedRecording(lib, dir, id)
        #expect(plainAudio(dir).isEmpty)
    }

    /// Unlocking while another note is being recorded leaves that recording alone.
    @Test func unlockLeavesTheRecordingUnderWayAlone() async throws {
        let dir = tempVault()
        let (lib, _, id) = try await recording(dir)
        _ = try await lib.runNetwork { try $0.lockNote(id: id) }
        try await lib.run { try $0.lockNow() }
        await lib.refresh()
        try await lib.unlock(password: password)
        #expect(lib.recorder.state == .recording && inProgress(dir) == ["caf", "m4a", "note"])
        await lib.recorder.stop()
        #expect(inProgress(dir).isEmpty && lib.recorder.error == nil)
        try await expectSealedRecording(lib, dir, id)
    }
}
