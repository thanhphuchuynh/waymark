import AppKit
import SwiftUI
import WaymarkKit

struct WaymarkCommands: Commands {
    @FocusedValue(\.browser) private var browser
    @FocusedValue(\.editor) private var editor
    @Environment(\.openWindow) private var openWindow
    @Environment(\.openSettings) private var openSettings
    @AppStorage("settingsTab") private var settingsTab = SettingsTab.general.rawValue

    var body: some Commands {
        CommandGroup(replacing: .newItem) {
            Button(browser?.selection == .templates ? "New Template" : "New Note") { Task { await browser?.createNote() } }
                .keyboardShortcut("n").disabled(browser == nil)
            Menu("New Note from Template") {
                if let browser { TemplateMenu(browser: browser) }
            }
            .disabled(browser == nil)
            TodaysNoteButton(browser: browser)
            Button("New Tab") { openTab(openWindow) }.keyboardShortcut("t")
            Button("New Window") { openWindow(id: "main") }.keyboardShortcut("n", modifiers: [.command, .shift])
            // The global shortcut is Carbon's, so it's shown in the title rather than as a key equivalent.
            Button("Quick Note (\(KeyCombo.load(.standard).display))") { QuickCaptureWindow.show() }
        }
        CommandGroup(after: .importExport) {
            Button("Import…") { browser?.showingImport = true }
                .keyboardShortcut("i", modifiers: [.command, .shift]).disabled(browser == nil)
            Button("Export as Markdown…") { settings(.export) }
        }
        CommandMenu("Note") {
            let note = browser?.openNote?.meta
            // Also while a locked note shows its placeholder (nothing open).
            let selected = browser?.selectedNoteId.flatMap { id in library.allNotes.first { $0.meta.id == id }?.meta }
            Menu("Status") {
                Button("None") { Task { await browser?.setStatus(nil) } }
                ForEach(NoteStatus.allCases) { s in Button(s.label) { Task { await browser?.setStatus(s) } } }
            }
            .disabled(note == nil)
            if let browser { MoveMenu(browser: browser).disabled(note == nil) }
            // The core's flag as the list has it: `openNote` can be behind another window's change.
            let isTemplate = selected?.template == true
            // A trashed note or a template has no reminder and no due date.
            Button("Remind Me…") { if let note { browser?.metaSheet = .reminder(note.id) } }
                .keyboardShortcut("r", modifiers: [.command, .shift]).disabled(note == nil || note?.trashed == true || isTemplate)
            Button("Due Date…") { if let note { browser?.metaSheet = .due(note.id) } }
                .keyboardShortcut("d", modifiers: [.command, .shift, .option]).disabled(note == nil || note?.trashed == true || isTemplate)
            Button(note?.pinned == true ? "Unpin" : "Pin") { Task { await browser?.setPinned(!(note?.pinned ?? false)) } }
                .keyboardShortcut("p", modifiers: [.command, .shift]).disabled(note == nil)
            Button(isTemplate ? "Stop Using as Template" : "Make Template") { Task { await browser?.setTemplate(!isTemplate) } }
                .disabled(selected == nil || selected?.locked == true || selected?.trashed == true)
            if library.recorder.state == .recording {
                Button("Stop Recording") { Task { await library.recorder.stop() } }
                    .keyboardShortcut("r", modifiers: [.command, .option])
            } else {
                Button("Record") { if let browser, let editor { editor.record(in: browser) } }
                    .keyboardShortcut("r", modifiers: [.command, .option])
                    .disabled(note == nil || note?.trashed == true || editor == nil || library.recorder.state != .idle
                              || note.map(RecordingModel.canRecord) == false)
            }
            Button("Show Changes") { browser?.showingChanges = true }
                .disabled(browser?.agentReview == nil)
            Button("Version History…") { browser?.showHistory() }
                .keyboardShortcut("y", modifiers: [.command, .option]).disabled(note == nil)
            Divider()
            Button("Lock Note") { Task { await browser?.lockSelectedNote() } }
                .disabled(selected == nil || selected?.locked == true || isTemplate)
            Button("Remove Lock") { Task { await browser?.removeLockFromSelectedNote() } }
                .disabled(selected?.locked != true)
            Button("Lock Now") { Task { await library.lockNow() } }
                .keyboardShortcut("l", modifiers: [.command, .control]).disabled(!library.lock.unlocked)
            Divider()
            // No ⌘⌫ here: in the editor it deletes to the start of the line. The note list handles it.
            Button("Move to Trash") { Task { await browser?.trash() } }
                .disabled(note == nil || note?.trashed == true)
        }
        CommandMenu("Format") {
            Group {
                Button("Heading 1") { editor?.run { setHeading($0, selection: $1, level: 1) } }.keyboardShortcut("1")
                Button("Heading 2") { editor?.run { setHeading($0, selection: $1, level: 2) } }.keyboardShortcut("2")
                Button("Heading 3") { editor?.run { setHeading($0, selection: $1, level: 3) } }.keyboardShortcut("3")
                Divider()
                Button("Bold") { editor?.run { wrap($0, selection: $1, marker: "**") } }.keyboardShortcut("b")
                Button("Italic") { editor?.run { wrap($0, selection: $1, marker: "_") } }.keyboardShortcut("i")
                Button("Code") { editor?.run { wrap($0, selection: $1, marker: "`") } }.keyboardShortcut("e")
                Button("Link") { editor?.run { makeLink($0, selection: $1) } }.keyboardShortcut("k")
                Button("Checkbox") { editor?.run { toggleTask($0, selection: $1) } }.keyboardShortcut("l", modifiers: [.command, .shift])
                Divider()
                Button("Insert Table") { editor?.table(.insertTable) }.keyboardShortcut("t", modifiers: [.command, .option])
                Menu("Table") { TableItems { editor?.table($0) } }.disabled(editor?.inTable != true)
            }
            .disabled(editor?.textView == nil)
        }
        SidebarCommands()
        CommandGroup(after: .sidebar) {
            if let browser {
                Picker("Sort By", selection: Binding(get: { browser.sort }, set: { browser.sort = $0 })) {
                    Text("Date Edited").tag(NoteSort.edited)
                    Text("Date Created").tag(NoteSort.created)
                    Text("Title").tag(NoteSort.title)
                    Text("Due Date").tag(NoteSort.due)
                }
                .disabled(browser.selection == .templates)
            }
        }
        CommandGroup(replacing: .help) {
            Button("Markdown & Shortcuts") { openWindow(id: "help") }
            Button("Connect an Agent…") { settings(.agents) }
        }
    }

    private func settings(_ tab: SettingsTab) {
        settingsTab = tab.rawValue
        openSettings()
    }
}

/// The Table menu, in the menu bar and in the text's context menu.
struct TableItems: View {
    /// The others are off.
    var can = Set(TableAction.allCases)
    let run: (TableAction) -> Void

    var body: some View {
        item("Add Row Above", .rowAbove)
        item("Add Row Below", .rowBelow).keyboardShortcut(.downArrow, modifiers: [.command, .option])
        item("Add Column Left", .columnLeft)
        item("Add Column Right", .columnRight).keyboardShortcut(.rightArrow, modifiers: [.command, .option])
        Divider()
        Menu("Align Column") {
            item("Left", .alignLeft)
            item("Center", .alignCenter)
            item("Right", .alignRight)
        }
        Divider()
        item("Delete Row", .deleteRow)
        item("Delete Column", .deleteColumn)
        Divider()
        item("Line Up Columns", .lineUp).keyboardShortcut("l", modifiers: [.command, .option])
    }

    private func item(_ title: String, _ action: TableAction) -> some View {
        Button(title) { run(action) }.disabled(!can.contains(action))
    }
}

/// Opens a window, showing `note` if there is one, and tabs it onto the current one.
@MainActor func openTab(_ openWindow: OpenWindowAction, note: String? = nil) {
    library.tabRequest = note
    let current = NSApp.keyWindow
    openWindow(id: "main")
    DispatchQueue.main.async {
        guard let current, let new = NSApp.keyWindow, new !== current else { return }
        current.addTabbedWindow(new, ordered: .above)
        new.makeKeyAndOrderFront(nil)
    }
}
