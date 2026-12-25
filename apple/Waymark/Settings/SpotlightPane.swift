import SwiftUI
import WaymarkKit

struct SpotlightPane: View {
    @AppStorage("spotlight") private var mode = SpotlightMode.on.rawValue
    var body: some View {
        Form {
            Picker("Show notes in Spotlight", selection: $mode) {
                Text("On (title and preview)").tag(SpotlightMode.on.rawValue)
                Text("Titles only").tag(SpotlightMode.titlesOnly.rawValue)
                Text("Off").tag(SpotlightMode.off.rawValue)
            }
            Text("Spotlight's index stays on this Mac but isn't encrypted by Waymark.")
                .font(.caption).foregroundStyle(.secondary)
        }
        .formStyle(.grouped)
        .onChange(of: mode) { SpotlightService.syncSoon(delay: 0) }
    }
}
