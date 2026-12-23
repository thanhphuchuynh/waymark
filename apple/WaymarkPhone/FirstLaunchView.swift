import SwiftUI
import WaymarkKit

/// Shown while the vault is empty and the user hasn't started: write here, or join a synced vault.
struct FirstLaunchView: View {
    let library: Library

    var body: some View {
        NavigationStack {
            VStack(spacing: 12) {
                Spacer()
                Image(systemName: "square.stack.3d.up").font(.system(size: 44, weight: .light)).foregroundStyle(.secondary)
                Text("Welcome to Waymark").font(.title2.weight(.semibold))
                Text("Notes stay on this iPhone. Turn on sync later to share them, encrypted, with your other devices.")
                    .foregroundStyle(.secondary).multilineTextAlignment(.center)
                Spacer()
                Button { library.markStarted() } label: { Text("Start writing").frame(maxWidth: .infinity) }
                    .buttonStyle(.borderedProminent)
                NavigationLink { JoinView(library: library) } label: { Text("Join a synced vault").frame(maxWidth: .infinity) }
                    .buttonStyle(.bordered)
            }
            .controlSize(.large)
            .padding(24)
        }
    }
}

struct JoinView: View {
    let library: Library
    var body: some View {
        Form { ServerSignInForm(library: library) }
            .navigationTitle("Join a synced vault")
            .navigationBarTitleDisplayMode(.inline)
    }
}
