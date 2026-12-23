import SwiftUI
import WaymarkKit

@main
struct WaymarkPhoneApp: App {
    @State private var library = Library()

    var body: some Scene {
        WindowGroup {
            Group {
                if case .failed(let message) = library.phase {
                    ContentUnavailableView("Waymark couldn’t open your notes", systemImage: "exclamationmark.triangle",
                                           description: Text(message))
                } else {
                    LibraryView(library: library)
                }
            }
            .task {
                let (dir, keychain) = resolveDataDir(arguments: CommandLine.arguments, environment: ProcessInfo.processInfo.environment)
                // No agent endpoint on a phone, and the app decides when to sync.
                let options = SessionOptions(agentEndpoint: false, autoSync: false,
                                             deviceName: UserDefaults.standard.string(forKey: "deviceName") ?? "iPhone")
                await library.open(dataDir: dir, keychain: keychain, options: options)
            }
        }
    }
}
