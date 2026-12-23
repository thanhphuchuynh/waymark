import SwiftUI
import WaymarkKit

@main
struct WaymarkPhoneApp: App {
    @State private var library = Library()

    var body: some Scene {
        WindowGroup {
            Group {
                switch library.phase {
                case .opening: ProgressView("Opening your notes…")
                case .firstLaunch: FirstLaunchView(library: library)
                case .vaultInUse: VaultInUseView(library: library)
                case .failed(let message): FailedView(library: library, message: message)
                case .ready: LibraryView(library: library)
                }
            }
            .task {
                let (dir, keychain) = resolveDataDir(arguments: CommandLine.arguments, environment: ProcessInfo.processInfo.environment)
                await library.open(dataDir: dir, keychain: keychain, options: phoneOptions())
            }
        }
    }
}

func savedDeviceName() -> String { UserDefaults.standard.string(forKey: "deviceName") ?? "iPhone" }

/// No agent endpoint on a phone, and the app decides when to sync.
/// Debug builds take `--agent-endpoint`, so UI tests can edit a note as an agent does.
func phoneOptions(deviceName: String = savedDeviceName()) -> SessionOptions {
    var endpoint = false
    #if DEBUG
    endpoint = CommandLine.arguments.contains("--agent-endpoint")
    #endif
    return SessionOptions(agentEndpoint: endpoint, autoSync: false, deviceName: deviceName)
}
