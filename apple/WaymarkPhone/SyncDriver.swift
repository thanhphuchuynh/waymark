@preconcurrency import BackgroundTasks  // BGTask is thread-safe, not yet marked Sendable
import UIKit
import WaymarkKit

/// Saves and syncs as the app opens, comes back and goes to the background, and when iOS
/// wakes it for a refresh (`SyncSchedule` decides what; this does it).
@MainActor
final class SyncDriver {
    static let refreshTask = "app.waymark.ios.sync"

    let library = Library()
    private var schedule = SyncSchedule()
    private var opening: Task<Void, Never>?
    /// Phases run one after another: a quick return must not undo what it just started.
    private var queue: Task<Void, Never>?
    private var ticker: Task<Void, Never>?
    /// The vault opened while the phone was locked: its sync key couldn't be read.
    private var openedLocked = false
    private var background = UIBackgroundTaskIdentifier.invalid

    /// Call before launch ends (iOS wants refresh handlers registered by then).
    func registerRefresh() {
        BGTaskScheduler.shared.register(forTaskWithIdentifier: Self.refreshTask, using: .main) { task in
            MainActor.assumeIsolated { self.refresh(task) }
        }
    }

    /// Opens the vault once, for the window or a background launch, whichever comes first.
    func open() async {
        if opening == nil {
            opening = Task {
                let (dir, keychain) = resolveDataDir(arguments: CommandLine.arguments, environment: ProcessInfo.processInfo.environment)
                openedLocked = !UIApplication.shared.isProtectedDataAvailable
                await library.open(dataDir: dir, keychain: keychain, options: phoneOptions())
                // Opening a signed-in vault connects to the server's events; not in the background.
                if UIApplication.shared.applicationState == .background { await library.setForeground(false) }
            }
        }
        await opening?.value
    }

    @discardableResult
    func phase(_ p: SyncSchedule.Phase) -> Task<Void, Never> {
        // Time to save and finish a round after the app leaves the screen.
        if p == .background, background == .invalid {
            background = UIApplication.shared.beginBackgroundTask(withName: "Save and sync") {
                MainActor.assumeIsolated { self.endBackground() }
            }
        }
        let previous = queue
        let task = Task {
            await previous?.value
            await open()
            await perform(p)
        }
        queue = task
        return task
    }

    private func perform(_ p: SyncSchedule.Phase) async {
        // iOS can build the window during a background launch: not a reason to go online.
        if p == .launch || p == .foreground, UIApplication.shared.applicationState == .background { return }
        let actions = schedule.phase(p)
        if actions.contains(.eventsOn) { await readKeyAgain() }
        for a in actions {
            // An expired refresh: stop before the next step (a round already running finishes).
            if Task.isCancelled { break }
            switch a {
            case .saveNow: await library.saveNow()
            case .syncNow: await library.syncRound()
            case .eventsOn: await library.setForeground(true)
            case .eventsOff: await library.setForeground(false)
            case .startTicking:
                ticker?.cancel()
                ticker = Task {
                    // The runtime's rules decide whether a round is due (30 s, 5 s after typing).
                    while !Task.isCancelled {
                        try? await Task.sleep(for: .seconds(1))
                        await library.syncTick()
                    }
                }
            case .stopTicking: ticker?.cancel(); ticker = nil
            case .scheduleRefresh:
                let r = BGAppRefreshTaskRequest(identifier: Self.refreshTask)
                r.earliestBeginDate = .now.addingTimeInterval(15 * 60)
                try? BGTaskScheduler.shared.submit(r)  // fails on the simulator
            }
        }
        if p == .background { endBackground() }
    }

    private func endBackground() {
        guard background != .invalid else { return }
        UIApplication.shared.endBackgroundTask(background)
        background = .invalid
    }

    /// Opened while locked, the vault has no sync key and looks signed out. Now that the phone
    /// is unlocked, open it again to read the key: not a sign-out.
    private func readKeyAgain() async {
        guard openedLocked, library.sync?.locked == true, library.usesKeychain else { return }
        openedLocked = false
        try? await library.reopen(options: phoneOptions())
    }

    private func refresh(_ task: BGTask) {
        let work = phase(.refresh)
        // Out of time: tell iOS now, without waiting for a round still on the network.
        task.expirationHandler = { @Sendable in
            work.cancel()
            task.setTaskCompleted(success: false)
        }
        Task {
            await work.value
            if !work.isCancelled { task.setTaskCompleted(success: true) }
        }
    }
}
