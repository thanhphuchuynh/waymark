import Foundation
import Testing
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
        lib.useTouchID = true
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
        lib.useTouchID = true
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
        lib.useTouchID = true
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
        lib.useTouchID = true   // on, but no key was saved
        #expect(!(await lib.unlockWithBiometrics()))
        #expect(gate.calls == 0)
    }

    @Test func staleKeychainKeyIsDroppedAndFallsBack() async throws {
        let keychain = MemoryLockKeychain()
        let lib = await lockLibrary(keychain: keychain)
        lib.useTouchID = true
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
        #expect(files.contains { $0.pathExtension == "locked" && $0.deletingLastPathComponent().lastPathComponent == "media" })
        // A recording isn't an image.
        await #expect(throws: WaymarkError.self) { _ = try await b.addImage(wav(seconds: 0.1)) }
    }
}
