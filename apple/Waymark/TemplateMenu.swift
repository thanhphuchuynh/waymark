import SwiftUI
import WaymarkKit

/// The template entries of the New Note button and the File menu: the templates, the first
/// nine with ⌥⌘1–9, then `extra` and Manage Templates….
struct TemplateMenu<Extra: View>: View {
    let browser: Browser
    var heading: String?
    @ViewBuilder var extra: Extra

    var body: some View {
        let entries = library.templateEntries
        if !entries.isEmpty {
            if let heading {
                Section(heading) { rows(entries) }
            } else {
                rows(entries)
                Divider()
            }
        }
        extra
        Button("Manage Templates…") { Task { await browser.select(.templates) } }
    }

    private func rows(_ entries: [TemplateEntry]) -> some View {
        ForEach(entries) { t in
            Button(t.title) { Task { await browser.newNote(from: t.id) } }
                .keyboardShortcut(t.number.map { KeyboardShortcut(KeyEquivalent(Character(String($0))), modifiers: [.command, .option]) })
        }
    }
}

extension TemplateMenu where Extra == EmptyView {
    init(browser: Browser) { self.init(browser: browser) {} }
}

/// Today's Note, in the New Note button's menu and the File menu.
struct TodaysNoteButton: View {
    let browser: Browser?

    var body: some View {
        Button("Today's Note") { Task { await browser?.openTodaysNote() } }
            .keyboardShortcut("d", modifiers: [.command, .shift]).disabled(browser == nil)
    }
}
