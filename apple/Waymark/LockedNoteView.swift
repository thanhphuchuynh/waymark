import SwiftUI
import WaymarkKit

/// In place of a locked note's editor while its key isn't held.
struct LockedNoteView: View {
    let note: NoteMeta
    let browser: Browser

    var body: some View {
        VStack(spacing: 12) {
            Image(systemName: "lock.fill").font(.system(size: 40)).foregroundStyle(.secondary)
            Text(note.title.isEmpty ? "Untitled" : note.title).font(.title2.weight(.semibold))
            Text("This note is locked").foregroundStyle(.secondary)
            HStack {
                if library.useTouchID && library.biometrics.available {
                    Button("Use Touch ID") { Task { _ = await library.unlockWithBiometrics() } }
                }
                Button("Use Lock Password…") { browser.lockSheet = .unlock }
            }
            .padding(.top, 6)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
