import AppKit
import SwiftUI
import WaymarkKit

/// The menu bar icon's menu (board MacCapture).
struct MenuBarMenu: View {
    @Environment(\.openWindow) private var openWindow
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        Button("New Quick Note") { QuickCaptureWindow.show() }
        Button("Today's Note") {
            Task {
                // The window opens also when it failed: it says why.
                if let id = await library.todaysNote(in: nil) { library.openRequest = id }
                openMain()
            }
        }
        .disabled(!library.canMakeNotes)
        Divider()
        ForEach(library.recentNotes(3), id: \.meta.id) { n in
            Button(n.meta.title.isEmpty ? "Untitled" : n.meta.title) {
                library.openRequest = n.meta.id
                openMain()
            }
        }
        Divider()
        Button("Open Waymark") { openMain() }
        Button("Sync Now") { Task { await library.syncNow() } }
            .disabled((library.sync?.folder == nil && library.sync?.server == nil) || library.sync?.locked == true)
        Button("Settings…") { NSApp.activate(); openSettings() }
        Divider()
        Button("Quit Waymark") { NSApp.terminate(nil) }
    }

    private func openMain() {
        NSApp.activate()
        let main = NSApp.windows.first { $0.identifier?.rawValue.hasPrefix("main") == true && $0.isVisible }
        if let main { main.makeKeyAndOrderFront(nil) } else { openWindow(id: "main") }
    }
}
