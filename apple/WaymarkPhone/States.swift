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
