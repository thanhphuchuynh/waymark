import SwiftUI
import WaymarkKit

/// Shown over a note list with no rows: the Mac's empty-notebook and no-results copy.
struct NoteListState: View {
    let browser: Browser
    let name: String
    var newNote: @MainActor () async -> Void = {}

    var body: some View {
        if browser.visibleNotes.isEmpty {
            if !browser.query.isEmpty {
                ContentUnavailableView {
                    Label("No notes in \(name) match “\(browser.query)”", systemImage: "magnifyingglass")
                } description: {
                    Text("Narrow with tag:rust · status:active · book:Work")
                } actions: {
                    if !browser.searchAll && browser.selection != .allNotes {
                        Button("Search all notebooks") { Task { await browser.searchEverywhere() } }
                    }
                }
            } else if browser.selection == .trash {
                ContentUnavailableView("Trash is empty", systemImage: "trash",
                                       description: Text("Notes you delete wait here until you empty it."))
            } else {
                ContentUnavailableView {
                    Label("No notes in \(name)", systemImage: "doc.text")
                } description: {
                    // The Mac's line without "Or drop .md files here.": no dropping on the phone.
                    Text("In a note, type [[ to link another note.")
                } actions: {
                    Button("New note") { Task { await newNote() } }
                }
            }
        }
    }
}

/// The Mac's open-phase messages.
struct VaultInUseView: View {
    let library: Library
    @State private var retrying = false
    var body: some View {
        ContentUnavailableView {
            Label("Waymark is open in another app", systemImage: "lock.rectangle.stack")
        } description: {
            Text("Quit the other Waymark app, then try again.")
        } actions: {
            Button(retrying ? "Trying…" : "Retry") {
                retrying = true
                Task { await library.retryOpen(); retrying = false }
            }
            .disabled(retrying)
        }
    }
}

struct FailedView: View {
    let library: Library
    let message: String
    var body: some View {
        ContentUnavailableView {
            Label("Waymark couldn’t open your notes", systemImage: "exclamationmark.triangle")
        } description: {
            Text(message)
        } actions: {
            Button("Retry") { Task { await library.retryOpen() } }
        }
    }
}
