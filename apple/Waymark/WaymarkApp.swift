import AppKit
import SwiftUI
import WaymarkKit

/// The app's one vault, shared by every window.
@MainActor let library = Library()

final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        let (dir, keychain) = resolveDataDir(arguments: CommandLine.arguments, environment: ProcessInfo.processInfo.environment)
        Task { await library.open(dataDir: dir, keychain: keychain) }
    }

    func applicationWillTerminate(_ notification: Notification) {
        library.shutdown()
    }
}

@main
struct WaymarkApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) var delegate
    @AppStorage("accent") private var accent = Accent.amber.rawValue

    var body: some Scene {
        WindowGroup(id: "main") {
            RootView()
                .tint(Accent(rawValue: accent)?.color ?? Accent.amber.color)
                .frame(minWidth: 820, minHeight: 480)
        }
        .defaultSize(width: 1180, height: 760)
        .windowResizability(.contentMinSize)
        .commands { WaymarkCommands() }

        Settings {
            SettingsView()
                .tint(Accent(rawValue: accent)?.color ?? Accent.amber.color)
        }
    }
}
