/// Performs `SyncSchedule`'s actions on a library: the phases one after another, a 1 s tick
/// while in the foreground. The iPhone app adds what only iOS has (background time, refresh tasks).
@MainActor
public final class SyncRunner {
    public let library: Library
    private var schedule = SyncSchedule()
    /// Phases run one after another: a quick return must not undo what it just started.
    private var queue: Task<Void, Never>?
    private var ticker: Task<Void, Never>?
    /// The save started as the app went to the background.
    public private(set) var saving: Task<Void, Never>?
    /// Before each phase; false skips it (the app opens the vault here).
    private let prepare: @MainActor (SyncSchedule.Phase) async -> Bool
    private let scheduleRefresh: @MainActor () -> Void

    public init(library: Library,
                prepare: @escaping @MainActor (SyncSchedule.Phase) async -> Bool = { _ in true },
                scheduleRefresh: @escaping @MainActor () -> Void = {}) {
        self.library = library
        self.prepare = prepare
        self.scheduleRefresh = scheduleRefresh
    }

    public var ticking: Bool { ticker != nil }

    @discardableResult
    public func phase(_ p: SyncSchedule.Phase) -> Task<Void, Never> {
        if p == .background {
            // Now, not after a phase still waiting on the network (a stalled round takes up to
            // 30 s, about all the time iOS gives): no new round, and the save starts.
            ticker?.cancel(); ticker = nil
            library.goingToBackground += 1  // before the cancel: no round may start after it
            saving = Task {
                await library.cancelSyncRound()  // a stalled round would hold the save up
                await library.saveNow()
                library.goingToBackground -= 1
            }
        }
        // The background phase's own round must not start before that cancel, which would end it.
        let cancelling = p == .background ? saving : nil
        let previous = queue
        let task = Task {
            await previous?.value
            await cancelling?.value
            if await prepare(p) { await perform(p) }
        }
        queue = task
        return task
    }

    private func perform(_ p: SyncSchedule.Phase) async {
        for a in schedule.phase(p) {
            // An expired refresh: stop before the next step (a round already running finishes).
            if Task.isCancelled { break }
            switch a {
            case .saveNow: await library.saveNow()  // again: typing since the first save
            case .syncNow: await library.syncRound()
            case .eventsOn: await library.setForeground(true)
            case .eventsOff: await library.setForeground(false)
            case .startTicking:
                ticker?.cancel()
                ticker = Task {
                    // The runtime's rules decide whether a round is due (30 s, 5 s after typing).
                    while !Task.isCancelled {
                        // Stopped mid-sleep: no last tick, it would start a round in the background.
                        guard (try? await Task.sleep(for: .seconds(1))) != nil else { return }
                        await library.syncTick()
                    }
                }
            case .stopTicking: ticker?.cancel(); ticker = nil
            case .scheduleRefresh: scheduleRefresh()
            }
        }
    }
}
