import Foundation
import Network
import Testing
@testable import WaymarkKit

// MARK: When the phone syncs

@Test func launchSyncsAndStartsTicking() {
    var s = SyncSchedule()
    #expect(s.phase(.launch) == [.eventsOn, .syncNow, .startTicking])
}

@Test func backgroundSavesFirst() {
    var s = SyncSchedule()
    _ = s.phase(.launch)
    #expect(s.phase(.background) == [.saveNow, .stopTicking, .eventsOff, .syncNow, .scheduleRefresh])
}

@Test func foregroundAfterBackgroundResumes() {
    var s = SyncSchedule()
    _ = s.phase(.launch)
    _ = s.phase(.background)
    #expect(s.phase(.foreground) == [.eventsOn, .syncNow, .startTicking])
}

/// The scene turns active right after launch: that isn't a second round.
@Test func foregroundRightAfterLaunchDoesNothing() {
    var s = SyncSchedule()
    _ = s.phase(.launch)
    #expect(s.phase(.foreground) == [])
    var t = SyncSchedule()
    _ = t.phase(.foreground)
    #expect(t.phase(.launch) == [])
}

@Test func refreshOnlySyncs() {
    var s = SyncSchedule()
    #expect(s.phase(.refresh) == [.syncNow, .scheduleRefresh])
}

// MARK: The library's side

/// Going to the background: typing still queued in a window reaches the note's file on disk
/// before iOS may end the app. Read while the library is open: closing it would save anyway.
@MainActor @Test func backgroundSaveWritesQueuedTyping() async throws {
    let dir = tempVault()
    let lib = await openLibrary(dir)
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    await b.edit(text: "first")
    try await Task.sleep(for: .milliseconds(700))  // the 500 ms autosave has written "first"
    b.type(text: "last words", in: id)  // queued, not sent yet
    await lib.saveNow()
    #expect(try noteFile(dir, id).contains("last words"))
}

@MainActor @Test func aSaveThatWorksTakesTheErrorAway() async throws {
    let dir = tempVault()
    let lib = await openLibrary(dir)
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    // A folder where the note's new file is written first: the save fails.
    let blocker = dir.appending(path: "notes/\(id).loro.tmp")
    try FileManager.default.createDirectory(at: blocker, withIntermediateDirectories: true)
    await b.edit(text: "typed")
    await lib.saveNow()
    #expect(lib.saveError != nil)
    try FileManager.default.removeItem(at: blocker)
    await lib.saveNow()
    #expect(lib.saveError == nil)
    #expect(try noteFile(dir, id).contains("typed"))
}

/// The note's file as the core wrote it (a Loro snapshot: the text is in it as UTF-8).
func noteFile(_ dir: URL, _ id: String) throws -> String {
    let files = FileManager.default.enumerator(at: dir, includingPropertiesForKeys: nil)!
    let url = try #require(files.compactMap { $0 as? URL }.first { $0.lastPathComponent == "\(id).loro" })
    return String(decoding: try Data(contentsOf: url), as: UTF8.self)
}

/// Going to the background while a phase still waits on the network (here a slow round): the
/// save starts at once, not after that phase.
@MainActor @Test func backgroundSaveDoesNotWaitForAPhaseOnTheNetwork() async throws {
    let dir = tempVault()
    let lib = await openLibrary(dir)
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    let saved = DispatchSemaphore(value: 0)
    let slow = Task {
        await lib.round { _ in
            if saved.wait(timeout: .now() + 20) == .timedOut { Issue.record("the save waited for the slow round") }
        }
    }
    try await Task.sleep(for: .milliseconds(50))
    let runner = SyncRunner(library: lib)
    runner.phase(.launch)  // its round waits for the slow one
    try await Task.sleep(for: .milliseconds(50))
    b.type(text: "last words", in: id)
    runner.phase(.background)
    let save = try #require(runner.saving, "the save waits behind the launch phase")
    await save.value
    saved.signal()
    #expect(try noteFile(dir, id).contains("last words"))
    await slow.value
}

/// From going to the background until the save is done, no round starts (a Sync Now or a
/// foreground round waiting on a cancelled one would hold the save up again); then rounds run.
@MainActor @Test func noRoundStartsBeforeTheBackgroundSave() async throws {
    let lib = await openLibrary()
    let runner = SyncRunner(library: lib)
    runner.phase(.background)
    #expect(await lib.round { _ in Issue.record("a round started before the save") } == nil)
    await runner.saving?.value
    #expect(await lib.round { _ in } != nil)
}

/// Once the app is going to the background, the 1 s tick can't start another round.
@MainActor @Test func backgroundStopsTheTickAtOnce() async throws {
    let runner = SyncRunner(library: await openLibrary())
    await runner.phase(.launch).value
    #expect(runner.ticking)
    runner.phase(.background)
    #expect(!runner.ticking)
}

/// Two Macs-in-a-test syncing through one folder (keychain off).
@MainActor
func syncedPair() async throws -> (Library, Library) {
    let folder = FileManager.default.temporaryDirectory.appending(path: "waymark-sync-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    let a = await openLibrary(), b = await openLibrary()
    let key = try await a.runNetwork { try $0.syncSetup(folder: folder.path, passphrase: "correct horse") }
    try await b.runNetwork { try $0.syncUnlock(folder: folder.path, secret: key) }
    await a.refresh(); await b.refresh()
    return (a, b)
}

private let goneForGood = "Waymark shows it only once, in Settings › Sync. Quit without saving it?"
private let comesBack = "You need it if you forget your password. It's in Settings › Sync. Quit without saving it?"

/// The key of a new sync folder: at risk while on its way, then kept until it is said to be
/// saved, also when the first round fails (here nothing but vault.json can be written).
@MainActor @Test func aNewSyncFoldersKeyIsKeptUntilItIsSaved() async throws {
    let folder = tempVault()
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    try FileManager.default.createSymbolicLink(atPath: folder.path + "/devices", withDestinationPath: "gone")
    let lib = await openLibrary()
    await #expect(throws: (any Error).self) { try await lib.setUpSync(folder: folder.path, passphrase: "short") }
    #expect(!lib.recoveryKeyAtRisk)
    let setUp = Task { try await lib.setUpSync(folder: folder.path, passphrase: "correct horse") }
    for _ in 0..<1000 where !lib.recoveryKeyAtRisk { await Task.yield() }
    #expect(lib.recoveryKeyAtRisk && lib.pendingRecoveryKey == nil)
    #expect(lib.recoveryKeyQuestion == goneForGood)
    try await setUp.value
    let key = try #require(lib.pendingRecoveryKey)
    #expect(key.account == nil)   // a folder has none
    #expect(lib.recoveryKeyAtRisk && lib.sync?.folder == folder.path && lib.lastError == nil)
    for _ in 0..<300 where lib.sync?.error == nil { try await Task.sleep(for: .milliseconds(20)) }
    #expect(lib.sync?.error != nil && lib.pendingRecoveryKey == key)
    #expect(lib.recoveryKeyQuestion == goneForGood)
    lib.recoveryKeySaved()
    #expect(!lib.recoveryKeyAtRisk && lib.recoveryKeyQuestion == nil)
}

/// A server that answers the question before a set-up, and hangs up on the set-up itself.
private final class HangsUp: Sendable {
    let port: UInt16
    private let listener: NWListener

    init() async throws {
        let parameters = NWParameters.tcp
        parameters.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .any)
        listener = try NWListener(using: parameters)
        listener.newConnectionHandler = { c in
            c.start(queue: .global())
            c.receive(minimumIncompleteLength: 1, maximumLength: 4096) { data, _, _, _ in
                guard data?.starts(with: Data("GET".utf8)) == true else { return c.cancel() }
                let body = #"{"salt":"00","kdf":{"m_kib":65536,"t":3,"p":1}}"#
                let answer = "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: \(body.utf8.count)\r\n\r\n\(body)"
                c.send(content: Data(answer.utf8), completion: .contentProcessed { _ in c.cancel() })
            }
        }
        listener.start(queue: .global())
        while listener.state != .ready { try await Task.sleep(for: .milliseconds(5)) }
        port = listener.port!.rawValue
    }
    deinit { listener.cancel() }
}

/// A set-up whose answer never comes, with the Keychain off: a key may still come with the next
/// sign-in, but only in this run, so quitting asks. Turning on a folder instead stays possible.
/// Where nobody answers at all, nothing was sent and no key can come.
@MainActor @Test func aSetUpWithoutAnAnswerPutsItsKeyAtRisk() async throws {
    let lib = await openLibrary()
    func failure(_ url: String) async -> String {
        do {
            try await lib.signInToServer(url: url, user: "alice", password: "correct horse battery", setupCode: "ABCD")
            return "signed in"
        } catch { return describe(error) }
    }
    #expect(await failure("notes.example.com") == "The server address must start with https://")
    #expect(!lib.recoveryKeyAtRisk)
    #expect(await !failure("http://127.0.0.1:9").contains("recovery key"))   // nobody listens there
    #expect(!lib.recoveryKeyAtRisk)
    let server = try await HangsUp()
    let said = await failure("http://127.0.0.1:\(server.port)")
    #expect(said.hasSuffix(". If the account was made all the same, its recovery key comes with your next sign-in, but only while Waymark stays open."), "\(said)")
    #expect(lib.recoveryKeyAtRisk && !lib.recoveryKeyComing && lib.pendingRecoveryKey == nil)
    #expect(lib.recoveryKeyQuestion == goneForGood)
    lib.pendingRecoveryKey = RecoveryKey(key: "WXYZ-2345", account: "alice on https://notes.example.com")
    #expect(lib.recoveryKeyQuestion == goneForGood)   // on the screen, but the Keychain hasn't got it
}

/// A server account's key that the Keychain took comes back at the next start.
@MainActor @Test func quittingLosesNoKeyThatTheKeychainHas() {
    let lib = Library()
    #expect(lib.recoveryKeyQuestion == nil)
    lib.pendingRecoveryKey = RecoveryKey(key: "WXYZ-2345", account: "alice on https://notes.example.com")
    #expect(lib.recoveryKeyQuestion == comesBack)
}

/// The phone editor's reload path, now that rounds bring other devices' text.
@MainActor @Test func syncedChangeIsOfferedAndTakenWithNothingUnsent() async throws {
    let (phone, mac) = try await syncedPair()
    let pb = Browser(library: phone), mb = Browser(library: mac)
    await pb.createNote()
    let id = try #require(pb.selectedNoteId)
    await pb.edit(text: "milk")
    await phone.syncRound()
    await mac.syncRound()
    await mb.selectNote(id)
    await mb.edit(text: "milk and eggs")
    await mac.syncRound()
    await phone.syncRound()
    let r = try #require(await waitForReload(pb))
    #expect(r.text == "milk and eggs")
    #expect(pb.acceptReload(r))
    #expect(pb.latestText(for: id) == "milk and eggs")
    #expect(pb.pendingReload == nil)
}

@MainActor @Test func syncedChangeIsDeclinedWithUnsentTypingAndOfferedAfterTheSave() async throws {
    let (phone, mac) = try await syncedPair()
    let pb = Browser(library: phone), mb = Browser(library: mac)
    await pb.createNote()
    let id = try #require(pb.selectedNoteId)
    await pb.edit(text: "milk\n")
    await phone.syncRound()
    await mac.syncRound()
    await mb.selectNote(id)
    await mb.edit(text: "milk\neggs")
    await mac.syncRound()
    await phone.syncRound()
    let r = try #require(await waitForReload(pb))
    pb.declineReload(r)  // the editor had typing not yet sent
    #expect(pb.pendingReload == nil)
    await pb.edit(text: "bread\nmilk\n")
    let again = try #require(await waitForReload(pb))
    #expect(again.from == "bread\nmilk\n")
    #expect(again.text.contains("bread") && again.text.contains("eggs"))
}

@MainActor
private func waitForReload(_ b: Browser) async -> Browser.Reload? {
    for _ in 0..<100 where b.pendingReload == nil { try? await Task.sleep(for: .milliseconds(20)) }
    return b.pendingReload
}

/// A round while the phone is locked (the sync key wasn't readable): skipped, no error shown.
@MainActor @Test func lockedRoundIsSilent() async throws {
    let (phone, _) = try await syncedPair()
    // Keychain off: opening again can't find the key, as on a locked phone.
    try await phone.reopen(options: SessionOptions(agentEndpoint: false, autoSync: false, deviceName: "iPhone"))
    #expect(phone.sync?.locked == true)
    await phone.syncRound()
    await phone.syncTick()
    #expect(phone.lastError == nil)
    #expect(phone.sync?.error == nil)
}

/// A round still talking to the server when the vault reopens (signing in with a new device
/// name) holds the old session: reopening waits for it instead of finding the vault in use.
@MainActor @Test func reopenWaitsForARoundInFlight() async throws {
    let lib = await openLibrary()
    // Longer than opening waits for the vault lock (5 s).
    let round = Task { await lib.round { _ in Thread.sleep(forTimeInterval: 6) } }
    try await Task.sleep(for: .milliseconds(50))
    let reopen = Task { try await lib.reopen(options: SessionOptions(agentEndpoint: false, autoSync: false, deviceName: "iPhone")) }
    try await Task.sleep(for: .milliseconds(50))
    // Skipped while reopening, not queued on the old session.
    #expect(await lib.round { _ in Issue.record("a round ran while the vault reopened") } == nil)
    await lib.syncNow()
    await round.value
    try await reopen.value
    #expect(lib.phase != .vaultInUse)
    #expect(lib.lastError == nil)
}
