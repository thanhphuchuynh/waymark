@preconcurrency import BackgroundTasks  // BGTask is thread-safe, not yet marked Sendable
import UIKit
import WaymarkKit

/// Saves and syncs as the app opens, comes back and goes to the background, and when iOS
/// wakes it for a refresh. `SyncRunner` does the work; this adds what only iOS has.
@MainActor
final class SyncDriver {
    static let refreshTask = "app.waymark.ios.sync"

    /// A DEBUG build given `-fakeNotifications` schedules into memory, never the real center;
    /// `-fakeBiometrics YES|NO` answers Face ID so, with the keys in memory, never a prompt.
    let library: Library = {
        #if DEBUG
        let args = CommandLine.arguments
        let notifications = args.contains("-fakeNotifications") ? FakeNotificationCenter(auth: .allowed) : nil
        if let i = args.firstIndex(of: "-fakeBiometrics"), i + 1 < args.count {
            return Library(notifications: notifications, biometrics: FakeBiometricGate(available: true, result: args[i + 1] == "YES"),
                           lockKeychain: MemoryLockKeychain())
        }
        return Library(notifications: notifications)
        #else
        return Library()
        #endif
    }()
    /// What couldn't be saved as the app left the screen, said when it's back. iOS can't be
    /// kept from quitting, so it's kept here until the user has seen it.
    var unsavedWhenLeft: String? {
        get { UserDefaults.standard.string(forKey: "unsavedWhenLeft") }
        set { UserDefaults.standard.set(newValue, forKey: "unsavedWhenLeft") }
    }
    private var runner: SyncRunner!
    private var opening: Task<Void, Never>?
    /// The vault opened while the phone was locked: its sync key couldn't be read.
    private var openedLocked = false
    private var background = UIBackgroundTaskIdentifier.invalid
    /// The refresh task was reported finished (its expiry and its end can race).
    private var refreshDone = true

    init() {
        runner = SyncRunner(library: library, prepare: { [unowned self] p in await self.prepare(p) }, scheduleRefresh: {
            let r = BGAppRefreshTaskRequest(identifier: Self.refreshTask)
            r.earliestBeginDate = .now.addingTimeInterval(15 * 60)
            try? BGTaskScheduler.shared.submit(r)  // fails on the simulator
        })
        // Done or Snooze on a killed app launches it in the background, maybe with no window to
        // open the vault. iOS keeps the app running until the delegate's handler returns, which
        // waits for this open, so no background task is needed.
        library.reminders.openVault = { [unowned self] in await self.open() }
    }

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
                // Images imported or synced without text; not waited for.
                Task(priority: .utility) { await library.mediaText.backfill() }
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
        let task = runner.phase(p)
        if p == .background {
            Task {
                if library.phase == .ready {
                    if library.lock.setUp { await library.lockNow() }
                    if let e = await library.unsavedBeforeQuit() { unsavedWhenLeft = e }
                }
                await task.value
                endBackground()
            }
        }
        return task
    }

    private func prepare(_ p: SyncSchedule.Phase) async -> Bool {
        await open()
        guard p == .launch || p == .foreground else { return true }
        // iOS can build the window during a background launch: not a reason to go online.
        if UIApplication.shared.applicationState == .background { return false }
        await readKeyAgain()
        return true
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
        refreshDone = false
        let finish = { @MainActor [unowned self] (ok: Bool) in
            guard !refreshDone else { return }
            refreshDone = true
            task.setTaskCompleted(success: ok)
        }
        // Out of time: tell iOS now, without waiting for a round still on the network.
        task.expirationHandler = { @Sendable in
            work.cancel()
            Task { @MainActor in finish(false) }
        }
        Task {
            await work.value
            finish(!work.isCancelled)
        }
    }
}
