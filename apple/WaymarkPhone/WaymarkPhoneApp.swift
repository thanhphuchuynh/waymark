import SwiftUI
import WaymarkKit

@main
struct WaymarkPhoneApp: App {
    private let driver = SyncDriver()
    @Environment(\.scenePhase) private var scenePhase
    @State private var unsaved: String?
    private var library: Library { driver.library }

    init() {
        driver.registerRefresh()
        #if DEBUG
        if CommandLine.arguments.contains("-fakeRecorder") { AudioInterruptions.useFakeRecorder(driver.library) }
        #endif
        // A recording cut short (a crash, iOS ending the app) becomes a "Recovered recording" note
        // in Inbox as the vault opens (`Library.open`).
        AudioInterruptions.watch(driver.library)
        // Before launch ends: a notification button that launched Waymark comes to it.
        driver.library.reminders.start()
    }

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
            .modifier(PrivacyCover(library: library))
            .task {
                await driver.phase(.launch).value
                await library.reminders.summarizeMissed()   // looks at the center again, then sums up what was missed
            }
            .alert("Not everything was saved", isPresented: Binding(get: { unsaved != nil }, set: { if !$0 { unsaved = nil } })) {
                Button("OK") { driver.unsavedWhenLeft = nil }
            } message: {
                Text(unsaved ?? "")
            }
            #if DEBUG
            .overlay(alignment: .bottomLeading) { FakeRequestsLabel(library: library) }
            #endif
        }
        .onChange(of: scenePhase) { _, p in
            switch p {
            case .active:
                unsaved = driver.unsavedWhenLeft
                let foreground = driver.phase(.foreground)
                Task {
                    await foreground.value
                    guard [.ready, .firstLaunch].contains(library.phase) else { return }   // the vault isn't open
                    await library.refresh()   // the day may have changed meanwhile
                    await library.reminders.summarizeMissed()
                }
            case .background: driver.phase(.background)
            default: break
            }
        }
    }
}

#if DEBUG
/// `-fakeNotifications`: the scheduled request ids, for UI tests to read.
private struct FakeRequestsLabel: View {
    let library: Library
    var body: some View {
        if let fake = library.reminders.center as? FakeNotificationCenter {
            TimelineView(.periodic(from: .now, by: 0.5)) { _ in
                Text(fake.requests.keys.sorted().joined(separator: ","))
                    .accessibilityIdentifier("reminder-requests")
            }
            .frame(width: 1, height: 1)
            .opacity(0.01)
            .allowsHitTesting(false)
        }
    }
}
#endif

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
