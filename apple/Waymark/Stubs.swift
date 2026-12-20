// Replaced in Mac Plan 2 Tasks 4 and 5.
import SwiftUI
import WaymarkKit

struct FirstLaunchView: View { let browser: Browser; var body: some View { Text("Welcome to Waymark") } }
struct VaultInUseView: View { var body: some View { Text("Waymark is open in another app") } }
struct FailedView: View { let message: String; var body: some View { Text(message) } }
struct UnlockView: View { let folder: String; var body: some View { Text("Unlock") } }
struct EmptyNotebookView: View { let name: String; let browser: Browser; var body: some View { Text("No notes in \(name)") } }
struct NoResultsView: View { let name: String; let browser: Browser; var body: some View { Text("No results") } }
struct SettingsView: View { var body: some View { Text("Settings") } }
struct WaymarkCommands: Commands { var body: some Commands { EmptyCommands() } }
