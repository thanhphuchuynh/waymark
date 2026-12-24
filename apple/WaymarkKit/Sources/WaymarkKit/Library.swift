import Foundation
import Observation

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
    /// A new account's recovery key, until the user confirms they saved it. Kept here, not in
    /// the Settings window, so closing the window mid-sign-in doesn't lose it.
    public var pendingRecoveryKey: String?
    public private(set) var unreadable: [String] = []
    public private(set) var saveError: String?
    public private(set) var lastError: String?
    /// A note the menu bar or Spotlight asks a window to open; the window clears it.
    public var openRequest: String?
    /// Runs after each successful refresh (the app keeps Spotlight current from it).
    @ObservationIgnored public var onRefresh: (@MainActor () -> Void)?

    @ObservationIgnored public let listener: SessionListener
    @ObservationIgnored private let relay: Relay
    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private var store: VaultStore?
    @ObservationIgnored private var location: (URL, Bool, SessionOptions?)?
    @ObservationIgnored private var browsers: [WeakBrowser] = []
    @ObservationIgnored private var inFlight: Task<Result<Void, Error>, Never>?
    @ObservationIgnored private var reopening = false
    /// Background saves under way (`SyncRunner`): no round starts, it would hold the save up.
    @ObservationIgnored var goingToBackground = 0
    @ObservationIgnored let imageCache = NSCache<NSString, NSData>()
    @ObservationIgnored public private(set) lazy var audio: AudioPlayer = {
        let player = AudioPlayer { [weak self] in await self?.recording($0) }
        player.allowed = { [weak self] in self?.recorder.state == .idle }   // not over a recording
        return player
    }()
    /// Speech to text for recordings. Set before the first use of `mediaText` or `recorder`.
    @ObservationIgnored public var transcriber: any Transcriber = Transcribers.system
    /// The recording under way, if any.
    @ObservationIgnored public lazy var recorder = RecordingModel(library: self)
    /// Goes up when recognised text may have changed: views reread it.
    public private(set) var mediaTextRevision = 0
    /// Recognises the text in images. The app calls `backfill()` once after opening the vault.
    @ObservationIgnored public private(set) lazy var mediaText = MediaTextQueue(library: self, transcriber: transcriber)

    public init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        relay = Relay()
        listener = relay
        relay.library = self
    }

    public func open(dataDir: URL, keychain: Bool, options: SessionOptions? = nil) async {
        location = (dataDir, keychain, options)
        phase = .opening
        do {
            try await load(dataDir, keychain, options)
            // Only here, not on `reopen`: a recording may be under way by then.
            if let store, await store.recoverRecordings() > 0 { await refresh() }
            let empty = allNotes.isEmpty && notebooks.isEmpty
            phase = empty && !defaults.bool(forKey: "didStart") ? .firstLaunch : .ready
        } catch WaymarkError.VaultInUse {
            phase = .vaultInUse
        } catch {
            phase = .failed(String(describing: error))
        }
    }

    private func load(_ dataDir: URL, _ keychain: Bool, _ options: SessionOptions?) async throws {
        let listener = self.listener
        // Opening can wait up to 5 s for the vault lock: never on the main thread.
        store = try await Task.detached { try VaultStore(dataDir: dataDir, keychain: keychain, options: options, listener: listener) }.value
        await refresh()
    }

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
                 s.syncStatus(), s.unreadable(), s.saveError())
            }
            (notebooks, tags, allNotes, sync, unreadable, saveError) = r
            // Notes arrived (an agent, sync): the welcome screen has done its job.
            if phase == .firstLaunch, !allNotes.isEmpty || !notebooks.isEmpty { markStarted() }
            onRefresh?()
        } catch {
            lastError = String(describing: error)
        }
    }

    public func count(_ item: SidebarItem) -> Int {
        let ids: Set<String> = if case .notebook(let id) = item { descendantIds(of: id, in: notebooks) } else { [] }
        return allNotes.filter { matches($0.meta, item, descendants: ids) }.count
    }

    /// Runs `body` on the vault, reports a failure, then refreshes.
    func act(_ body: @Sendable (Session) throws -> Void) async {
        do { try await run(body) } catch { lastError = String(describing: error) }
        await refresh()
    }

    public func createNotebook(name: String, parent: String?) async {
        await act { _ = try $0.createNotebook(name: name, parent: parent) }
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
        if let e = try? await run({ $0.saveNow() }) { saveError = e }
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

    public func signInToServer(url: String, user: String, password: String, setupCode: String?) async throws {
        if let key = try await runNetwork({ try $0.serverSignIn(url: url, user: user, password: password, setupCode: setupCode) }) {
            pendingRecoveryKey = key
        }
        markStarted()
        await refresh()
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

    func report(_ error: Error) { lastError = String(describing: error) }

    /// Waits until every window's queued typing and title changes are saved (for quitting).
    public func drain() async {
        for w in browsers { await w.browser?.flush() }
    }

    func mediaTextChanged() { mediaTextRevision += 1 }

    /// The app itself changed the note: every window showing it offers the new text now.
    func noteReplaced(_ id: String) async {
        for w in browsers { await w.browser?.offerReload(id) }
    }

    fileprivate func changed(id: String?, source: ChangeSource) async {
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

    /// Titles of notes not in Trash, for `[[` completion.
    public var noteTitles: [String] {
        allNotes.filter { !$0.meta.trashed && !$0.meta.title.isEmpty }.map(\.meta.title)
            .sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }
    }
}

extension Library {
    /// The newest untrashed notes, for the menu bar.
    public func recentNotes(_ n: Int) -> [NoteSummary] {
        Array(allNotes.filter { !$0.meta.trashed }.sorted { $0.meta.updatedAt > $1.meta.updatedAt }.prefix(n))
    }
}
