import Foundation
import Observation

/// A recovery key to show.
public struct RecoveryKey: Identifiable, Equatable, Sendable {
    public let key: String
    /// Whose it is on which Waymark server; nil for a sync folder.
    public var account: String?
    public var id: String { key }
}

/// The app's one open vault: what the sidebar and every window show.
@Observable @MainActor
public final class Library {
    public enum Phase: Equatable { case opening, firstLaunch, ready, vaultInUse, failed(String) }

    public private(set) var phase: Phase = .opening
    public private(set) var notebooks: [Notebook] = []
    public private(set) var tags: [TagDef] = []
    /// Every note, trashed ones included.
    public private(set) var allNotes: [NoteSummary] = []
    public private(set) var sync: SyncState?
    public private(set) var syncing = false
    /// The recovery key of a new account or sync folder, until the user confirms they saved it.
    /// Kept here, not in the Settings window, so closing the window meanwhile doesn't lose it.
    public internal(set) var pendingRecoveryKey: RecoveryKey?
    public private(set) var recoveryKeyComing = false
    /// One waits that the Keychain didn't take, such as that of a set-up that broke off: it can
    /// still come, but only in this run.
    private var recoveryKeyInMemory = false
    /// A recovery key is on its way or not yet saved: quitting asks first.
    public var recoveryKeyAtRisk: Bool { recoveryKeyComing || recoveryKeyInMemory || pendingRecoveryKey != nil }
    /// What quitting asks then. Only a server account's key that the Keychain took comes back at
    /// the next start; any other is lost for good.
    public var recoveryKeyQuestion: String? {
        guard recoveryKeyAtRisk else { return nil }
        let comesBack = !recoveryKeyComing && !recoveryKeyInMemory && pendingRecoveryKey?.account != nil
        return comesBack
            ? "You need it if you forget your password. It's in Settings › Sync. Quit without saving it?"
            : "Waymark shows it only once, in Settings › Sync. Quit without saving it?"
    }
    public private(set) var unreadable: [String] = []
    public private(set) var saveError: String?
    public private(set) var lastError: String?
    /// Why the last thing a person asked for failed, in words to show; the window that shows it
    /// clears it. Sync and refreshing have their own lines.
    public var actionError: String?
    public private(set) var lock = LockStatus(setUp: false, unlocked: false, keys: [])
    /// Locked notes no held key opens: shown locked, and nothing of them is kept.
    public private(set) var lockedAway: Set<String> = []
    public private(set) var agentsSeePersonal = false
    /// The template today's note is made from, as chosen, also when it can't be used.
    public private(set) var dailyTemplate: String?
    /// What happens to the links to a note you rename. Read here: asking the vault can take seconds.
    public private(set) var onRename = OnRename.ask
    /// Touch ID / Face ID opens locked notes on this device. Change it with `setTouchID`.
    public private(set) var useTouchID: Bool {
        didSet { defaults.set(useTouchID, forKey: "lockTouchID") }
    }
    @ObservationIgnored public let biometrics: any BiometricGate
    @ObservationIgnored private let givenKeychain: (any LockKeychain)?
    /// Set by `open`: the system's, or in memory with the Keychain off.
    @ObservationIgnored private(set) var lockKeychain: any LockKeychain = MemoryLockKeychain()
    /// A note the menu bar or Spotlight asks a window to open; the window clears it.
    public var openRequest: String?
    /// Notes just made whose editor hasn't placed the cursor yet, or focused the title.
    @ObservationIgnored var carets: [String: CaretStart] = [:]
    @ObservationIgnored var titleFocus: Set<String> = []
    /// The note a new tab should show; the tab clears it.
    public var tabRequest: String?
    /// The Reminders list should show (the missed-reminders notification was opened); the window clears it.
    public var openReminders = false
    /// The user turned Waymark's notifications off: reminders still show in the list.
    public internal(set) var notificationsOff = false
    /// Schedules reminder notifications. The app calls `reminders.start()` at launch.
    @ObservationIgnored public let reminders: ReminderScheduler
    /// Runs after each successful refresh (the app keeps Spotlight current from it).
    @ObservationIgnored public var onRefresh: (@MainActor () -> Void)?

    @ObservationIgnored public let listener: SessionListener
    @ObservationIgnored private let relay: Relay
    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private var store: VaultStore?
    @ObservationIgnored private var location: (URL, Bool, SessionOptions?)?
    @ObservationIgnored private var browsers: [WeakBrowser] = []
    /// Notes being locked: no recording starts in them.
    @ObservationIgnored var locking: Set<String> = []
    /// Ends each import under way (Mac); one is here until its log is written.
    @ObservationIgnored var stopImport: [UUID: () -> Void] = [:]
    /// The Touch ID prompt showing: other asks wait for its answer instead of a second prompt.
    @ObservationIgnored var biometricUnlock: Task<Bool, Never>?
    @ObservationIgnored private var inFlight: Task<Result<Void, Error>, Never>?
    @ObservationIgnored private var reopening = false
    /// Refreshes when the next reminder fires or the day changes, so the lists move along.
    @ObservationIgnored private var wake: Task<Void, Never>?
    /// Background saves under way (`SyncRunner`): no round starts, it would hold the save up.
    @ObservationIgnored var goingToBackground = 0
    @ObservationIgnored let imageCache = NSCache<NSString, NSData>()
    @ObservationIgnored public private(set) lazy var audio: AudioPlayer = {
        let player = AudioPlayer { [weak self] in await self?.recording($0) }
        player.allowed = { [weak self] in self?.recorder.state == .idle }   // not over a recording
        player.locked = { [weak self] in self?.inLockedNote($0) == true }
        player.stillUsed = { [weak self] in try? await self?.run { $0.touchUnlocked() } }
        return player
    }()
    /// Speech to text for recordings. Set before the first use of `mediaText` or `recorder`.
    @ObservationIgnored public var transcriber: any Transcriber = Transcribers.system
    /// The recording under way, if any.
    @ObservationIgnored public lazy var recorder = RecordingModel(library: self)
    /// Draws the diagrams and formulas of notes.
    @ObservationIgnored public private(set) lazy var renderer = Renderer()
    /// Goes up when recognised text may have changed: views reread it.
    public private(set) var mediaTextRevision = 0
    /// Recognises the text in images. The app calls `backfill()` once after opening the vault.
    @ObservationIgnored public private(set) lazy var mediaText = MediaTextQueue(library: self, transcriber: transcriber)

    /// `notifications`, `biometrics`, `lockKeychain`: the system's unless given (tests and UI
    /// tests pass fakes).
    public init(defaults: UserDefaults = .standard, notifications: (any NotificationCenterClient)? = nil,
                biometrics: any BiometricGate = SystemBiometricGate(), lockKeychain: (any LockKeychain)? = nil) {
        self.defaults = defaults
        self.biometrics = biometrics
        givenKeychain = lockKeychain
        useTouchID = defaults.bool(forKey: "lockTouchID")
        relay = Relay()
        listener = relay
        reminders = ReminderScheduler(center: notifications ?? SystemNotificationCenter(), defaults: defaults)
        relay.library = self
        reminders.library = self
        NotificationCenter.default.addObserver(forName: .NSSystemTimeZoneDidChange, object: nil, queue: .main) { [weak self] _ in
            Task { @MainActor in await self?.timeZoneChanged() }
        }
    }

    /// "Today" in the core follows the device's zone.
    private func sendTimeZone() async {
        do { try await run { try $0.setTimeZone(zone: TimeZone.current.identifier) } } catch { note(error) }
    }

    private func timeZoneChanged() async {
        NSTimeZone.resetSystemTimeZone()
        guard store != nil else { return }
        await sendTimeZone()
        await refresh()
    }

    public func open(dataDir: URL, keychain: Bool, options: SessionOptions? = nil) async {
        location = (dataDir, keychain, options)
        lockKeychain = givenKeychain ?? (keychain ? SystemLockKeychain() : MemoryLockKeychain())
        phase = .opening
        do {
            try await load(dataDir, keychain, options)
            // Only here, not on `reopen`: a recording may be under way by then.
            await recoverRecordings()
            let empty = allNotes.isEmpty && notebooks.isEmpty
            phase = empty && !defaults.bool(forKey: "didStart") ? .firstLaunch : .ready
        } catch WaymarkError.VaultInUse {
            phase = .vaultInUse
        } catch {
            phase = .failed(String(describing: error))
        }
    }

    /// Launch: recordings left in progress become notes (see `VaultStore.recoverRecordings`).
    func recoverRecordings() async {
        if let store, await store.recoverRecordings() > 0 { await refresh() }
    }

    /// Unlocked: recordings that waited for a locked note's key go into it.
    func recoverLockedRecordings() async {
        await drain()
        guard let store else { return }
        let added = await store.attachLockedRecordings(except: recorder.recorder.inUse)
        guard !added.isEmpty else { return }
        await refresh()
        for (id, hash) in added {
            await noteReplaced(id)
            await mediaText.enqueue(noteId: id, hash: hash, kind: .audio)
        }
    }

    private func load(_ dataDir: URL, _ keychain: Bool, _ options: SessionOptions?) async throws {
        let listener = self.listener
        // Opening can wait up to 5 s for the vault lock: never on the main thread.
        store = try await Task.detached { try VaultStore(dataDir: dataDir, keychain: keychain, options: options, listener: listener) }.value
        await sendTimeZone()
        await refresh()
        // Waymark ended before the person said they saved it.
        if pendingRecoveryKey == nil, let k = try? await run({ $0.unsavedRecoveryKey() }) {
            pendingRecoveryKey = RecoveryKey(key: k.key, account: "\(k.user) on \(k.server)")
        }
        await reminders.applyQueued()
    }

    var isOpen: Bool { store != nil }

    /// Opens the vault again with new options, keeping the phase: the iPhone saves a new device
    /// name just before signing in, and the runtime reads it only when the vault opens.
    public func reopen(options: SessionOptions) async throws {
        guard let (dir, keychain, _) = location else { return }
        reopening = true
        defer { reopening = false }
        _ = await inFlight?.value
        store?.shutdown()
        store = nil  // the last reference: the old session lets go of the vault lock
        location = (dir, keychain, options)
        do { try await load(dir, keychain, options) } catch {
            // No vault open now: the open-phase screens offer Retry.
            phase = if case WaymarkError.VaultInUse = error { .vaultInUse } else { .failed(String(describing: error)) }
            throw error
        }
    }

    public func retryOpen() async {
        guard let (dir, keychain, options) = location else { return }
        await open(dataDir: dir, keychain: keychain, options: options)
    }

    /// The vault folder, once `open` has been called.
    public var dataDir: URL? { location?.0 }

    /// Whether the sync key is remembered in the Keychain (only for the shared notes folder).
    public var usesKeychain: Bool { location?.1 ?? false }

    public func markStarted() {
        defaults.set(true, forKey: "didStart")
        if phase == .firstLaunch { phase = .ready }
    }

    public func run<T: Sendable>(_ body: @Sendable (Session) throws -> T) async throws -> T {
        guard let store else { throw WaymarkError.Invalid(message: "The vault isn't open.") }
        return try await store.run(body)
    }

    /// `run` for calls that may wait on the network (see `VaultStore.network`).
    public func runNetwork<T: Sendable>(_ body: @escaping @Sendable (Session) throws -> T) async throws -> T {
        guard let store else { throw WaymarkError.Invalid(message: "The vault isn't open.") }
        return try await store.network(body)
    }

    public func refresh() async {
        let all = NoteFilter(notebookId: nil, tag: nil, status: nil, trashed: false)
        let trashed = NoteFilter(notebookId: nil, tag: nil, status: nil, trashed: true)
        do {
            let r = try await run { s in
                (s.notebooks(), s.tags(), try s.listNotes(filter: all) + s.listNotes(filter: trashed),
                 s.syncStatus(), s.unreadable(), s.saveError(), s.lockStatus(), s.agentsSeePersonal(), Set(s.lockedAway()), s.dailyTemplate(),
                 s.onRename())
            }
            let wasAway = lockedAway
            let wasLocked = Set(allNotes.filter { $0.meta.locked }.map(\.meta.id))
            // The lists hold every note, trashed ones too: one that leaves them was deleted.
            let listed = Set(allNotes.map(\.meta.id))
            (notebooks, tags, allNotes, sync, unreadable, saveError, lock, agentsSeePersonal, lockedAway, dailyTemplate, onRename) = r
            let gone = listed.subtracting(allNotes.map(\.meta.id)), goneLocked = gone.intersection(wasLocked)
            for w in browsers { w.browser?.notesGone(gone, locked: goneLocked) }
            // What a window still has of a deleted locked note is locked away with the keys, as any other.
            if !lock.unlocked { lockedAway.formUnion(browsers.flatMap { $0.browser?.heldDeletedLocked ?? [] }) }
            // Notes no held key opens now (idle, Lock Now, a lock by sync, a key merged away):
            // what was decrypted of them for showing and playing goes too.
            let away = lockedAway.subtracting(wasAway).union(goneLocked), back = wasAway.subtracting(lockedAway)
            if !away.isEmpty {
                // ponytail: every image, not just theirs; the cache refills as images show.
                imageCache.removeAllObjects()
                renderer.drop()
                let open = openNotes.filter { away.contains($0.meta.id) }
                audio.stop { hash in open.contains { $0.body.contains(hash) } }
                if !lock.unlocked { audio.stopIfLocked() }
                for w in browsers { w.browser?.dropLockedText() }
            }
            // Before anything is awaited: what a lock takes away goes at once.
            let justLocked = Set(allNotes.filter { $0.meta.locked }.map(\.meta.id)).subtracting(wasLocked)
            for w in browsers { w.browser?.libraryRefreshed(justLocked: justLocked, gone: gone) }
            for w in browsers where !back.isEmpty { await w.browser?.keysBack(back) }
            keepUnsavedError()
            // Notes arrived (an agent, sync): the welcome screen has done its job.
            if phase == .firstLaunch, !allNotes.isEmpty || !notebooks.isEmpty { markStarted() }
            onRefresh?()
            await reminders.reconcile()
            scheduleWake()
        } catch {
            lastError = String(describing: error)
        }
    }

    public func count(_ item: SidebarItem) -> Int {
        if item == .reminders { return allNotes.filter { !$0.meta.trashed && $0.reminder != nil }.count }
        let ids: Set<String> = if case .notebook(let id) = item { descendantIds(of: id, in: notebooks) } else { [] }
        return allNotes.filter { matches($0.meta, item, descendants: ids) }.count
    }

    /// Runs `body` on the vault, reports a failure, then refreshes.
    func act(_ body: @Sendable (Session) throws -> Void) async {
        do { try await run(body) } catch { report(error) }
        await refresh()
    }

    /// `personal`: in the Personal section (top level only: a child takes its parent's).
    public func createNotebook(name: String, parent: String?, personal: Bool = false) async {
        await act {
            let id = try $0.createNotebook(name: name, parent: parent)
            if personal { try $0.setNotebookPersonal(id: id, personal: true) }
        }
    }
    public func renameNotebook(id: String, name: String) async { await act { try $0.renameNotebook(id: id, name: name) } }
    public func moveNotebook(id: String, parent: String?) async { await act { try $0.moveNotebook(id: id, newParent: parent) } }
    /// Its notes, and those of the notebooks inside it, go to Trash.
    public func deleteNotebook(id: String) async { await act { try $0.deleteNotebook(id: id) } }
    public func emptyTrash() async { await act { _ = try $0.emptyTrash() } }

    public func syncNow() async {
        syncing = true
        _ = await inFlight?.value  // a timer's round already running: this one after it
        if case .failure(let e) = await round({ _ = try $0.syncNow() }) { lastError = String(describing: e) }
        await refresh()
        syncing = false
    }

    // MARK: The phone's sync life cycle (`autoSync` off: the app says when)

    /// Saves typed text now (going to the background): the windows' queued typing first, so
    /// it reaches the core before the core writes to disk.
    public func saveNow() async {
        await drain()
        do { saveError = try await run { $0.saveNow() } } catch { return }   // no vault open
        keepUnsavedError()
    }

    /// Ends a round in flight: it holds the core's vault lock while it talks to the server,
    /// and a save would wait behind it.
    public func cancelSyncRound() async {
        try? await runNetwork { $0.cancelSyncRound() }  // off the actor: a queued save may be holding it
    }

    /// A round if one is due: 5 s after an edit pause, every 30 s, or when the server said so.
    public func syncTick() async {
        guard canSync else { return }  // every second: not even a hop to the core without a target
        await round { $0.syncTick() }
    }

    /// Set up, with its key (none if the phone was locked as the vault opened).
    private var canSync: Bool { sync.map { ($0.folder != nil || $0.server != nil) && !$0.locked } ?? false }

    /// A round now, for launch, foreground, background and refresh. Errors show in the sync
    /// line as usual, never as an alert; with no key (the phone was locked as the vault
    /// opened) there's nothing to do.
    public func syncRound() async {
        _ = await inFlight?.value  // a tick's round may have started before the last save
        guard canSync else { return }
        await round { _ = try $0.syncNow() }
    }

    /// Opens (`true`) or closes the server events connection.
    public func setForeground(_ on: Bool) async { try? await run { $0.setForeground(on: on) } }

    /// One round at a time, and none while the vault reopens: a round holds the session it
    /// started on, so reopening waits for it (`reopen`) rather than find the vault in use.
    /// Nil when skipped.
    @discardableResult
    func round(_ body: @escaping @Sendable (Session) throws -> Void) async -> Result<Void, Error>? {
        guard !reopening, inFlight == nil, goingToBackground == 0 else { return nil }
        let t = Task { () -> Result<Void, Error> in
            do { try await runNetwork(body); return .success(()) } catch { return .failure(error) }
        }
        inFlight = t
        let r = await t.value
        inFlight = nil
        return r
    }

    /// Makes `folder` a new sync vault. The first round is the runtime's, once the key is here.
    public func setUpSync(folder: String, passphrase: String) async throws {
        recoveryKeyComing = true
        defer { recoveryKeyComing = false }
        pendingRecoveryKey = RecoveryKey(key: try await run { try $0.syncSetup(folder: folder, passphrase: passphrase) })
        markStarted()
        await refresh()
    }

    public func signInToServer(url: String, user: String, password: String, setupCode: String?) async throws {
        recoveryKeyComing = setupCode != nil
        defer { recoveryKeyComing = false }
        let key: String?
        do {
            key = try await runNetwork { try $0.serverSignIn(url: url, user: user, password: password, setupCode: setupCode) }
        } catch {
            await checkRecoveryKey()
            throw error
        }
        await checkRecoveryKey()   // before the key shows: the question on quitting depends on it
        if let key {
            let (name, server) = (user.trimmingCharacters(in: .whitespaces), url.trimmingCharacters(in: .whitespaces))
            pendingRecoveryKey = RecoveryKey(key: key, account: "\(name) on \(server)")
        }
        markStarted()
        await refresh()
    }

    private func checkRecoveryKey() async {
        recoveryKeyInMemory = (try? await run { $0.recoveryKeyAtRisk() }) ?? false
    }

    /// The person saved the key they were shown: nothing of it stays here.
    public func recoveryKeySaved() {
        guard let key = pendingRecoveryKey?.key else { return }
        pendingRecoveryKey = nil
        Task {
            try? await run { $0.recoveryKeySaved(key: key) }
            await checkRecoveryKey()
        }
    }

    /// Flushes unsaved text. Call on quit.
    public func shutdown() { store?.shutdown() }

    func register(_ b: Browser) {
        browsers.removeAll { $0.browser == nil }
        browsers.append(WeakBrowser(browser: b))
    }

    /// A window saved text: the other windows showing that note offer a reload.
    func noteEdited(_ id: String, by editor: Browser) {
        for w in browsers where w.browser !== editor {
            Task { await w.browser?.externalChange(id) }
        }
    }

    func report(_ error: Error, saying words: String? = nil) {
        note(error)
        actionError = words ?? describe(error)
    }

    /// A failure of something nobody asked for just now.
    func note(_ error: Error) { lastError = String(describing: error) }

    /// Typing a lock or a deletion elsewhere kept from being saved is said in `saveError` until
    /// it is.
    func keepUnsavedError() {
        if browsers.contains(where: { $0.browser?.holdsUnsavedDeletedText == true }) {
            saveError = saveError ?? deletedElsewhere
        }
        guard browsers.contains(where: { $0.browser?.holdsUnsavedLockedText == true }) else { return }
        saveError = saveError ?? "Typing in a locked note isn't saved yet. Unlock to save it."
    }

    /// On saves the unlocked keys (the others at the next unlock); off deletes every copy.
    public func setTouchID(_ on: Bool) async {
        useTouchID = on
        // ponytail: a key merged away on another device stays in the Keychain; it opens nothing new.
        if on { await saveKeys() } else { for k in lock.keys { lockKeychain.delete(id: k.keyId) } }
    }

    /// What the windows have open.
    var openNotes: [NoteWithVersion] { browsers.compactMap { $0.browser?.openNote } }

    /// Waits until every window's queued typing and title changes are saved (for quitting).
    public func drain() async {
        for w in browsers { await w.browser?.flush() }
    }

    /// Before quitting: Update Links just pressed, and with Always update a rename whose title
    /// still has the cursor, change the links first.
    public func finishRenames() async {
        for w in browsers { await w.browser?.finishRename() }
    }

    func mediaTextChanged() { mediaTextRevision += 1 }

    /// The app itself changed the note: every window showing it offers the new text now.
    func noteReplaced(_ id: String) async {
        for w in browsers { await w.browser?.offerReload(id) }
    }

    fileprivate func changed(id: String?, source: ChangeSource) async {
        for w in browsers { w.browser?.changedOutside(id) }
        await refresh()
        if source == .sync { mediaTextChanged() }
        for w in browsers { await w.browser?.externalChange(id) }
        // Notes from another device may hold images nobody has read yet.
        if source == .sync { Task(priority: .utility) { await mediaText.backfill() } }
    }

    fileprivate func statusChanged(_ s: SyncState) { sync = s }
}

/// Core callbacks arrive on Rust threads; hop to the main actor.
private final class Relay: SessionListener, @unchecked Sendable {
    weak var library: Library?
    func noteChanged(id: String, source: ChangeSource) {
        Task { @MainActor [weak library] in await library?.changed(id: id, source: source) }
    }
    func notesChanged() {
        Task { @MainActor [weak library] in await library?.changed(id: nil, source: .sync) }
    }
    func syncStatusChanged(status: SyncState) {
        Task { @MainActor [weak library] in library?.statusChanged(status) }
    }
}

private final class WeakBrowser {
    weak var browser: Browser?
    init(browser: Browser) { self.browser = browser }
}

// MARK: Editor support

extension Library {
    /// A vault image's bytes, decrypted once and then cached.
    public func image(_ hash: String) async -> Data? {
        if let d = imageCache.object(forKey: hash as NSString) { return d as Data }
        guard let img = try? await run({ try $0.image(hash: hash) }) else { return nil }
        imageCache.setObject(img.bytes as NSData, forKey: hash as NSString)
        return img.bytes
    }

    /// A recording's bytes. Not cached: they can be 200 MB.
    // ponytail: decrypted whole, once for the card's length and again to play.
    public func recording(_ hash: String) async -> Data? {
        try? await run { try $0.media(hash: hash).bytes }
    }

    /// Titles of notes, not templates or those in Trash, for `[[` completion.
    public var noteTitles: [String] {
        allNotes.filter { !$0.meta.trashed && !$0.meta.template && !$0.meta.title.isEmpty }.map(\.meta.title)
            .sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }
    }
}

extension Library {
    /// The newest untrashed notes, for the menu bar.
    public func recentNotes(_ n: Int) -> [NoteSummary] {
        Array(allNotes.filter { !$0.meta.trashed && !$0.meta.template }.sorted { $0.meta.updatedAt > $1.meta.updatedAt }.prefix(n))
    }
}

// MARK: Reminders and due dates

extension Library {
    /// `at` is stored as wall-clock time in the device's zone, with that zone.
    public func setReminder(id: String, at: Date, repeat rep: Repeat, message: String?) async {
        _ = await reminders.ensurePermission()
        let zone = TimeZone.current
        await metaAction(id) { _ = try $0.setReminder(id: id, at: localTime(at, in: zone), zone: zone.identifier, repeat: rep, message: message) }
    }

    public func clearReminder(id: String) async { await metaAction(id) { _ = try $0.clearReminder(id: id) } }
    public func markDone(id: String, key: String) async { await metaAction(id) { _ = try $0.markReminderDone(id: id, key: key) } }
    public func snooze(id: String, until: Date) async {
        await metaAction(id) { _ = try $0.snoozeReminder(id: id, untilMs: Int64(until.timeIntervalSince1970 * 1000)) }
    }

    /// `date` nil removes it. `remind`: true reminds at 09:00 that day, false drops that
    /// reminder, nil moves it along with the date.
    public func setDue(id: String, date: DateComponents?, remind: Bool?) async {
        if remind == true { _ = await reminders.ensurePermission() }
        let due = date.map { String(format: "%04d-%02d-%02d", $0.year ?? 0, $0.month ?? 0, $0.day ?? 0) }
        await metaAction(id) { _ = try $0.setDue(id: id, due: due, remind: remind) }
    }

    /// `act`, then windows showing the note pick up its new details.
    private func metaAction(_ id: String, _ body: @Sendable (Session) throws -> Void) async {
        await act(body)
        await noteReplaced(id)
    }

    /// Overdue (oldest first), Today and Upcoming (soonest first); empty groups left out.
    public func reminderGroups() -> [(ReminderBucket, [NoteSummary])] {
        let live = allNotes.filter { !$0.meta.trashed && $0.reminder != nil }
        func when(_ n: NoteSummary, due: Bool) -> Int64 {
            let v = n.reminder!
            return (due ? v.dueAt ?? v.nextAt : v.nextAt ?? v.dueAt) ?? .max
        }
        return [ReminderBucket.overdue, .today, .upcoming].compactMap { b in
            let n = live.filter { $0.reminder?.bucket == b }.sorted { when($0, due: b == .overdue) < when($1, due: b == .overdue) }
            return n.isEmpty ? nil : (b, n)
        }
    }

    /// The sidebar badge: overdue plus today's, red when anything is overdue.
    public var reminderBadge: (count: Int, overdue: Bool) {
        let buckets = allNotes.filter { !$0.meta.trashed }.compactMap { $0.reminder?.bucket }
        return (buckets.filter { $0 != .upcoming }.count, buckets.contains(.overdue))
    }

    /// Sleeps until the earliest next occurrence or midnight, whichever comes first, then refreshes.
    func scheduleWake() {
        wake?.cancel()
        let now = Date.now
        let cal = Calendar.current
        let midnight = cal.date(byAdding: .day, value: 1, to: cal.startOfDay(for: now))!
        let next = allNotes.filter { !$0.meta.trashed }.compactMap { $0.reminder?.nextAt }.min().map { instant(ms: $0) }
        let at = min(next ?? midnight, midnight)
        wake = Task { [weak self] in
            try? await Task.sleep(for: .seconds(max(1, at.timeIntervalSince(now) + 1)))
            guard !Task.isCancelled else { return }
            self?.wake = nil
            await self?.refresh()
        }
    }
}
