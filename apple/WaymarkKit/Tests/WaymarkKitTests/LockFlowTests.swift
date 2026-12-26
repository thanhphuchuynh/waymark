import Foundation
import Testing
@testable import WaymarkKit

/// What the Mac and iPhone windows drive: Lock Note's sheets, Merge, the set-up check, quitting.
@MainActor @Suite struct LockFlowTests {
    private let password = "correct horse"

    private func library() async -> Library {
        let lib = Library(defaults: suite(), notifications: FakeNotificationCenter(auth: .allowed),
                          biometrics: FakeBiometricGate(available: false, result: false), lockKeychain: MemoryLockKeychain())
        await lib.open(dataDir: tempVault(), keychain: false)
        return lib
    }

    private func note(_ b: Browser, _ text: String = "secret words") async throws -> String {
        await b.createNote()
        await b.edit(text: text)
        return try #require(b.selectedNoteId)
    }

    private func isLocked(_ lib: Library, _ id: String) -> Bool { lib.allNotes.first { $0.meta.id == id }?.meta.locked == true }

    @Test func firstLockNoteSetsUpTheLockThenLocks() async throws {
        let lib = await library()
        let b = Browser(library: lib)
        let id = try await note(b)
        await b.lockSelectedNote()
        #expect(b.lockSheet == .setUp && !isLocked(lib, id))
        _ = try await lib.setUpLock(password: password, hint: nil, vaultRecoveryKey: nil)
        await b.lockSheetDone(true)
        #expect(b.lockSheet == nil && isLocked(lib, id) && b.lockError == nil)
        // Keys held: no sheet.
        let other = try await note(b, "more")
        await b.lockSelectedNote()
        #expect(b.lockSheet == nil && isLocked(lib, other))
    }

    @Test func lockNoteAsksForThePasswordWhenTheKeysAreAway() async throws {
        let lib = await library()
        let b = Browser(library: lib)
        _ = try await lib.setUpLock(password: password, hint: nil, vaultRecoveryKey: nil)
        await lib.lockNow()
        let id = try await note(b)
        await b.lockSelectedNote()
        #expect(b.lockSheet == .unlock && !isLocked(lib, id))
        try await lib.unlock(password: password)
        await b.lockSheetDone(true)
        #expect(isLocked(lib, id))
    }

    @Test func aCancelledSheetLocksNothingLater() async throws {
        let lib = await library()
        let b = Browser(library: lib)
        let id = try await note(b)
        await b.lockSelectedNote()
        await b.lockSheetDone(false)
        _ = try await lib.setUpLock(password: password, hint: nil, vaultRecoveryKey: nil)
        await lib.lockNow()
        b.lockSheet = .unlock   // Use Lock Password… on a placeholder: nothing to do after
        try await lib.unlock(password: password)
        await b.lockSheetDone(true)
        #expect(!isLocked(lib, id))
    }

    @Test func removeLockAsksForThePasswordFirst() async throws {
        let lib = await library()
        let b = Browser(library: lib)
        let id = try await note(b)
        _ = try await lib.setUpLock(password: password, hint: nil, vaultRecoveryKey: nil)
        try await lib.lockNote(id)
        await lib.lockNow()
        await b.removeLockFromSelectedNote()
        #expect(b.lockSheet == .unlock && isLocked(lib, id))
        try await lib.unlock(password: password)
        await b.lockSheetDone(true)
        #expect(!isLocked(lib, id))
    }

    @Test func noPreviewOrShareForALockedNoteEvenUnlocked() async throws {
        let lib = await library()
        let b = Browser(library: lib)
        let id = try await note(b)
        #expect(b.openNotePreviewAllowed)
        _ = try await lib.setUpLock(password: password, hint: nil, vaultRecoveryKey: nil)
        try await lib.lockNote(id)
        #expect(lib.lock.unlocked && b.openNote != nil && !b.openNotePreviewAllowed)
    }

    @Test func setUpProblemIsNilWithoutSyncAndFailsClosedWhenDevicesCantBeChecked() async throws {
        #expect(await library().lockSetUpProblem() == nil)
        let (a, _) = try await syncedPair()
        #expect(await a.lockSetUpProblem() == nil)
        let folder = try #require(a.sync?.folder)
        try FileManager.default.removeItem(atPath: folder)
        #expect(await a.lockSetUpProblem() == "Sync folder not found")
    }

    @Test func outdatedDevicesAreNamed() {
        #expect(outdatedDevicesMessage(["Studio"]) == "Update Waymark on Studio before locking notes")
        #expect(outdatedDevicesMessage(["Studio", "Air"]) == "Update Waymark on Studio and Air before locking notes")
    }

    @Test func mergeKeepsTheOlderKey() async throws {
        let (a, b) = try await syncedPair()
        _ = try await a.setUpLock(password: password, hint: nil, vaultRecoveryKey: nil)
        try await Task.sleep(for: .milliseconds(5))   // made later: the newer key
        _ = try await b.setUpLock(password: "battery staple", hint: nil, vaultRecoveryKey: nil)
        let older = try #require(a.lock.keys.first?.keyId)
        await a.syncRound(); await b.syncRound(); await a.syncRound()
        await a.refresh()
        #expect(a.lock.keys.count == 2 && a.lock.keys[0].keyId == older)
        try await a.unlock(password: "battery staple")
        try await a.mergeLockKeys()
        #expect(a.lock.keys.map(\.keyId) == [older])
    }

    /// The by-hand check's disk and search half: a locked note with an image, after Lock Now.
    @Test func aLockedNoteLeavesNoPlainFileAndNoBodyMatch() async throws {
        let dir = tempVault()
        let lib = Library(defaults: suite(), notifications: FakeNotificationCenter(auth: .allowed),
                          biometrics: FakeBiometricGate(available: false, result: false), lockKeychain: MemoryLockKeychain())
        await lib.open(dataDir: dir, keychain: false)
        let b = Browser(library: lib)
        let id = try await note(b, "zebrafish")
        let png = Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==")!
        await b.edit(text: "zebrafish\n" + (try await b.addImage(png)))
        await b.lockSelectedNote()
        _ = try await lib.setUpLock(password: password, hint: nil, vaultRecoveryKey: nil)
        await b.lockSheetDone(true)
        await lib.lockNow()
        let files = FileManager.default.enumerator(at: dir, includingPropertiesForKeys: nil)?.compactMap { $0 as? URL } ?? []
        #expect(!files.contains { $0.lastPathComponent == "\(id).loro" })
        #expect(files.contains { $0.lastPathComponent == "\(id).locked" })
        #expect(try await lib.run { try $0.search(query: "zebrafish") }.isEmpty)
        #expect(b.openNote == nil)
    }

    /// A lock made on another device reaches a window that never held the key.
    @Test func aLockBySyncDropsTheNotesTextImagesAudioAndPanel() async throws {
        let (a, b) = try await syncedPair()
        let ab = Browser(library: a), bb = Browser(library: b)
        await ab.createNote()
        let id = try #require(ab.selectedNoteId)
        let png = Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==")!
        let image = try await ab.addImage(png)
        let audio = try await a.run { try $0.addMediaFor(noteId: id, bytes: wav(seconds: 10)).hash }
        await ab.edit(text: "secret words\n\(image)\n\(audio)")
        await a.syncRound(); await b.syncRound()
        await bb.selectNote(id)
        let hash = String(image.dropFirst("![](wm-img://".count).dropLast())
        #expect(await b.image(hash) == png)
        // By hand: macOS may empty the cache at any time, and there must be one to drop.
        b.imageCache.setObject(png as NSData, forKey: hash as NSString)
        #expect(b.imageCache.object(forKey: hash as NSString) != nil)
        bb.panel = .image(hash)
        await b.audio.toggle(hash: audio)
        #expect(b.audio.current == audio && bb.openNote != nil)

        _ = try await a.setUpLock(password: password, hint: nil, vaultRecoveryKey: nil)
        try await a.lockNote(id)
        await a.syncRound(); await b.syncRound()
        await b.refresh()   // what the listener does after the round
        await bb.flush()
        #expect(b.lockedAway.contains(id))
        #expect(bb.openNote == nil && bb.latestText(for: id) == nil && bb.panel == nil)
        #expect(b.imageCache.object(forKey: hash as NSString) == nil && b.audio.current == nil)
    }

    /// Two lock passwords, one held: the other's note is locked here, and opens from itself.
    @Test func aNoteOfTheKeyNotHeldIsLockedAndUnlocksFromItsPlaceholder() async throws {
        let (a, b) = try await syncedPair()
        _ = try await a.setUpLock(password: password, hint: nil, vaultRecoveryKey: nil)
        _ = try await b.setUpLock(password: "battery staple", hint: nil, vaultRecoveryKey: nil)
        let bb = Browser(library: b)
        let id = try await note(bb, "the other key's words")
        try await b.lockNote(id)
        await b.syncRound(); await a.syncRound()
        let ab = Browser(library: a)
        await ab.selectNote(id)
        #expect(a.lock.unlocked && a.lockedAway.contains(id) && ab.openNote == nil)
        await ab.removeLockFromSelectedNote()
        #expect(ab.lockSheet == .unlock && isLocked(a, id))
        try await a.unlock(password: "battery staple")
        await ab.lockSheetDone(true)
        #expect(!a.lockedAway.contains(id) && !isLocked(a, id))
        #expect(ab.openNote?.body == "the other key's words")   // opened again after the unlock
    }

    @Test func oneTouchIDPromptForMany() async throws {
        let gate = FakeBiometricGate(available: true, result: true)
        let lib = Library(defaults: suite(), notifications: FakeNotificationCenter(auth: .allowed),
                          biometrics: gate, lockKeychain: MemoryLockKeychain())
        await lib.open(dataDir: tempVault(), keychain: false)
        await lib.setTouchID(true)
        _ = try await lib.setUpLock(password: password, hint: nil, vaultRecoveryKey: nil)
        await lib.lockNow()
        async let one = lib.unlockWithBiometrics()
        async let two = lib.unlockWithBiometrics()
        #expect(await (one, two) == (true, true))
        #expect(gate.calls == 1 && lib.lock.unlocked)
    }

    @Test func quittingSaysWhatIsntSaved() async throws {
        let lib = await library()
        let b = Browser(library: lib)
        let id = try await note(b)
        #expect(await lib.unsavedBeforeQuit() == nil)
        _ = try await lib.setUpLock(password: password, hint: nil, vaultRecoveryKey: nil)
        try await lib.lockNote(id)
        try await lib.run { try $0.lockNow() }   // the idle lock, ahead of the typing below
        b.type(text: "secret words, typed late", in: id)
        for _ in 0..<200 where lib.lock.unlocked { try await Task.sleep(for: .milliseconds(10)) }
        #expect(await lib.unsavedBeforeQuit() != nil)
    }
}
