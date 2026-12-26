import CoreSpotlight
import AppKit
import SwiftUI
import UserNotifications
import WaymarkKit

/// The importer on the real Apple Notes. A DEBUG build can be pointed at a synthetic container
/// with `--apple-notes-container <dir>`.
@MainActor func makeImportModel() -> ImportModel {
    #if DEBUG
    let args = CommandLine.arguments
    if let i = args.firstIndex(of: "--apple-notes-container") {
        // A missing value must not fall back to the real container.
        return ImportModel(library: library, container: URL(filePath: i + 1 < args.count ? args[i + 1] : "/nonexistent"))
    }
    #endif
    return ImportModel(library: library)
}

/// The app's one vault, shared by every window. A DEBUG build given `-fakeNotifications` schedules
/// into memory, never the real notification center.
@MainActor let library: Library = {
    #if DEBUG
    if CommandLine.arguments.contains("-fakeNotifications") { return Library(notifications: FakeNotificationCenter(auth: .allowed)) }
    #endif
    return Library()
}()

final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        PreviewFile.clear()
        let (dir, keychain) = resolveDataDir(arguments: CommandLine.arguments, environment: ProcessInfo.processInfo.environment)
        #if DEBUG
        if CommandLine.arguments.contains("-fakeRecorder") { useFakeRecorder() }
        #endif
        library.recorder.onStoppedUnexpectedly = Self.tellIfAway
        // Before launching ends: a notification button that launched Waymark comes to it.
        library.reminders.start(arguments: CommandLine.arguments, environment: ProcessInfo.processInfo.environment)
        Task {
            await library.open(dataDir: dir, keychain: keychain)
            await library.reminders.summarizeMissed()   // looks at the center again, then sums up what was missed
            await library.mediaText.backfill()  // images imported or synced without text
        }
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didWakeNotification, object: nil, queue: .main) { _ in
            Task { @MainActor in
                guard [.ready, .firstLaunch].contains(library.phase) else { return }   // the vault isn't open
                await library.refresh()   // the day may have changed while asleep
                await library.reminders.summarizeMissed()
            }
        }
        // Locked notes lock as the Mac sleeps or its screen locks.
        let lockNow: @Sendable (Notification) -> Void = { _ in
            Task { @MainActor in if library.lock.unlocked { await library.lockNow() } }
        }
        for name in [NSWorkspace.willSleepNotification, NSWorkspace.screensDidSleepNotification] {
            NSWorkspace.shared.notificationCenter.addObserver(forName: name, object: nil, queue: .main, using: lockNow)
        }
        DistributedNotificationCenter.default().addObserver(forName: .init("com.apple.screenIsLocked"), object: nil,
                                                            queue: .main, using: lockNow)
        _ = HotKey.shared.register(KeyCombo.load(.standard)) { QuickCaptureWindow.toggle() }
        SpotlightService.start()
    }

    /// The panel shows the reason; someone looking elsewhere gets a notification too.
    @MainActor private static func tellIfAway(_ message: String) {
        guard !NSApp.isActive else { return }
        NSApp.requestUserAttention(.criticalRequest)
        let content = UNMutableNotificationContent()
        content.title = "Waymark"
        content.body = message
        content.sound = .default
        let request = UNNotificationRequest(identifier: "recording-stopped", content: content, trigger: nil)
        Task {
            let center = UNUserNotificationCenter.current()
            // Asked the first time it's needed; refused, the Dock bounce remains.
            guard (try? await center.requestAuthorization(options: [.alert, .sound])) == true else { return }
            try? await center.add(request)
        }
    }

    /// A Spotlight result was opened, even before any window exists: the first ready window opens it.
    func application(_ application: NSApplication, continue userActivity: NSUserActivity,
                     restorationHandler: @escaping ([any NSUserActivityRestoring]) -> Void) -> Bool {
        guard userActivity.activityType == CSSearchableItemActionType,
              let id = userActivity.userInfo?[CSSearchableItemActivityIdentifier] as? String else { return false }
        library.openRequest = id
        return true
    }

    #if DEBUG
    /// A synthesized tone in place of the microphone, and made-up words in place of speech recognition.
    @MainActor private func useFakeRecorder() {
        library.transcriber = FakeTranscriber(text: "Hello from the fake recorder. These words are made up. Click any word to jump there.")
        library.recorder = RecordingModel(library: library, input: { ToneInput() }, microphoneAllowed: { true },
                                          requestPermission: { true })
    }
    #endif

    /// Saves queued typing and titles in every window first, then the core's buffers.
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        if library.recorder.state == .recording {
            let alert = NSAlert()
            alert.messageText = "Stop recording and quit?"
            alert.informativeText = "The recording is saved in its note first."
            alert.addButton(withTitle: "Stop and Quit")
            alert.addButton(withTitle: "Cancel")
            if alert.runModal() != .alertFirstButtonReturn { return .terminateCancel }
        }
        if library.recoveryKeyAtRisk {
            let alert = NSAlert()
            alert.messageText = "Save your recovery key"
            alert.informativeText = "Waymark shows it only once, in Settings › Sync. Quit without saving it?"
            alert.addButton(withTitle: "Cancel")
            alert.addButton(withTitle: "Quit")
            if alert.runModal() != .alertSecondButtonReturn { return .terminateCancel }
        }
        var replied = false, asking = false
        let finish = { (quit: Bool) in
            guard !replied else { return }
            replied = true
            if quit {
                PreviewFile.clear()
                library.shutdown()
            }
            sender.reply(toApplicationShouldTerminate: quit)
        }
        let ask = { (unsaved: String) in
            guard !replied, !asking else { return }
            asking = true
            let alert = NSAlert()
            alert.messageText = "Quit without saving everything?"
            alert.informativeText = unsaved
            alert.addButton(withTitle: "Cancel")
            alert.addButton(withTitle: "Quit Anyway")
            finish(alert.runModal() == .alertSecondButtonReturn)
        }
        Task { @MainActor in
            async let imports: Void = library.stopImports()   // with their logs
            await library.recorder.stop()   // or waits for a stop under way
            await imports
            if let unsaved = await library.unsavedBeforeQuit() { ask(unsaved) } else if !asking { finish(true) }
        }
        // A stuck sync folder mustn't keep Waymark from quitting, but what is known unsaved is asked.
        DispatchQueue.main.asyncAfter(deadline: .now() + 5) {
            if let unsaved = library.saveError { ask(unsaved) } else if !asking { finish(true) }
        }
        return .terminateLater
    }
}

@main
struct WaymarkApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) var delegate
    @AppStorage("accent") private var accent = Accent.amber.rawValue
    @AppStorage("showMenuBarIcon") private var showMenuBarIcon = true

    var body: some Scene {
        WindowGroup(id: "main") {
            RootView()
                // Spotlight results go to an existing window instead of opening a new one.
                .handlesExternalEvents(preferring: ["*"], allowing: ["*"])
                .tint(Accent(rawValue: accent)?.color ?? Accent.amber.color)
                .frame(minWidth: 820, minHeight: 480)
        }
        .defaultSize(width: 1180, height: 760)
        .windowResizability(.contentMinSize)
        .commands { WaymarkCommands() }

        MenuBarExtra("Waymark", systemImage: "square.stack.3d.up.fill", isInserted: $showMenuBarIcon) { MenuBarMenu() }

        Window("Markdown & Shortcuts", id: "help") { HelpWindow() }
            .defaultSize(width: 640, height: 720)

        Settings {
            SettingsView()
                .tint(Accent(rawValue: accent)?.color ?? Accent.amber.color)
        }
    }
}
