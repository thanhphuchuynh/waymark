import SwiftUI
import WaymarkKit

/// File › Import…: Apple Notes or a folder of Markdown, through Connect → Preview → Done.
struct ImportWindow: View {
    private enum Tab: String, CaseIterable { case appleNotes = "Apple Notes", markdown = "Markdown files" }

    let browser: Browser
    @StateObject private var model = makeImportModel()
    @Environment(\.dismiss) private var dismiss
    @State private var tab = Tab.appleNotes
    /// A scan is in flight: nothing may start another one.
    @State private var busy = false
    /// Apple Notes shows what it found before moving on to the preview.
    @State private var continued = false
    @State private var atTopLevel = false
    @State private var keepDates = true
    @State private var includeTrashed = false
    @State private var folderName = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 14) {
                Text("Import Notes").font(.title2.bold())
                Picker("Source", selection: $tab) {
                    ForEach(Tab.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                }
                .pickerStyle(.segmented).labelsHidden().fixedSize()
                .disabled(busy || isRunning || isDone)
                stepsRow
            }
            .padding([.horizontal, .top], 24)
            VStack(alignment: .leading, spacing: 14) { content }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                .padding(24)
            Divider()
            HStack(spacing: 8) { footer }.padding(.horizontal, 24).padding(.vertical, 14)
        }
        .frame(width: 620, height: 560)
        .interactiveDismissDisabled(isRunning)
        .task { await connect() }
        .onChange(of: tab) {
            continued = false
            Task { await model.reset(); await connect() }
        }
        .onDisappear { Task { await model.reset() } }
    }

    // MARK: Steps

    private var isRunning: Bool { if case .running = model.step { true } else { false } }
    private var isDone: Bool { if case .done = model.step { true } else { false } }
    private var found: ImportPreview? { if case .preview(let p) = model.step { p } else { nil } }
    private var showsPreview: Bool { found != nil && (tab == .markdown || continued) }

    private var stepsRow: some View {
        let at = isDone ? 2 : showsPreview || isRunning ? 1 : 0
        return HStack(spacing: 18) {
            ForEach(Array([tab == .appleNotes ? "Connect" : "Choose", "Preview", "Done"].enumerated()), id: \.offset) { i, name in
                Label(name, systemImage: i < at ? "checkmark.circle.fill" : "\(i + 1).circle\(i == at ? ".fill" : "")")
                    .fontWeight(i == at ? .semibold : .regular)
                    .foregroundStyle(i == at ? .primary : .secondary)
                    .accessibilityValue(i == at ? "Current step" : "")
            }
        }
        .font(.callout)
    }

    @ViewBuilder private var content: some View {
        switch model.step {
        case .permissionNeeded: permission
        case .unsupported: unsupported
        case .running(let done, let total):
            Text("Importing…").font(.headline)
            ProgressView(value: Double(done), total: Double(max(total, 1)))
            Text("\(done) of \(total) notes").foregroundStyle(.secondary).monospacedDigit()
        case .done(let created, let issues): doneView(created, issues)
        case .preview(let p) where showsPreview: previewView(p)
        case .connect, .preview:
            if tab == .appleNotes { appleConnect } else { markdownChoose }
        }
    }

    @ViewBuilder private var appleConnect: some View {
        secondary("Reads your notes from Apple Notes on this Mac. Notes only on your iPhone need to be in iCloud first.")
        if busy {
            HStack(spacing: 8) { ProgressView().controlSize(.small); Text("Looking for Apple Notes…") }
        } else if found != nil {
            let total = model.accounts.reduce(0) { $0 + Int($1.noteCount) }
            Label("Found Apple Notes · \(count(total, "note")) in \(count(model.accounts.count, "account"))",
                  systemImage: "checkmark.circle.fill").foregroundStyle(.green)
            GroupBox {
                ForEach(model.accounts, id: \.id) { a in
                    HStack { Text(a.name).bold(); Spacer(); secondary(count(Int(a.noteCount), "note")) }.padding(4)
                }
            }
        }
        errorText
        Spacer()
        fallbackLink("Or import notes you exported with File › Export as › Markdown")
    }

    @ViewBuilder private var markdownChoose: some View {
        secondary("Import a folder of Markdown files. Subfolders become notebooks, and tags and images come across.")
        Button("Choose Folder…") {
            guard let url = chooseFolder() else { return }
            folderName = url.lastPathComponent
            Task { await scanning { await model.chooseMarkdownFolder(url) } }
        }
        .disabled(busy)
        secondary("Or add single .md or .txt files to the selected notebook. You can also drop them on the note list.")
        Button("Choose Files…") { if chooseAndImport(into: browser) { dismiss() } }.disabled(busy)
        if busy { HStack(spacing: 8) { ProgressView().controlSize(.small); Text("Reading the folder…") } }
        errorText
    }

    @ViewBuilder private var permission: some View {
        secondary("Reads your notes from Apple Notes on this Mac. Notes only on your iPhone need to be in iCloud first.")
        GroupBox {
            VStack(alignment: .leading, spacing: 10) {
                Text("macOS didn’t let Waymark read Apple Notes").font(.headline)
                secondary("Allow it once in System Settings, then come back and try again.")
                Text("1. Open **Privacy & Security › Full Disk Access**.\n2. Turn on **Waymark**.\n3. Return here and choose Try Again.")
                HStack {
                    Button("Open System Settings") {
                        NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")!)
                    }
                    .buttonStyle(.borderedProminent)
                    Button("Try Again") { Task { await connect() } }.disabled(busy)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading).padding(8)
        }
        Spacer()
        fallbackLink("Or import notes you exported with File › Export as › Markdown")
    }

    @ViewBuilder private var unsupported: some View {
        Label("This version of Apple Notes isn't supported yet. Use Export as Markdown instead", systemImage: "exclamationmark.triangle")
        fallbackLink("Or import notes you exported with File › Export as › Markdown")
    }

    @ViewBuilder private func previewView(_ p: ImportPreview) -> some View {
        HStack(spacing: 10) {
            tile(p.notes, "note"); tile(p.notebooks, "notebook"); tile(p.images, "image")
            tile(p.alreadyImported, "already imported", plural: false)
        }
        secondary("Also: \(count(Int(p.recordings), "recording")) · \(count(Int(p.tags), "tag"))")
        if p.skippedLocked > 0 {
            secondary("\(count(Int(p.skippedLocked), "locked note")) will be skipped")
        }
        if p.possibleDuplicates > 0 {
            secondary("\(count(Int(p.possibleDuplicates), "note")) may duplicate notes already in Waymark (same title and date).")
        }
        Picker("Put notebooks", selection: $atTopLevel) {
            Text("Inside “\(rootName)”").tag(false)
            Text("At the top level").tag(true)
        }
        .pickerStyle(.radioGroup)
        Toggle("Keep dates", isOn: $keepDates)
        if tab == .appleNotes {
            Toggle("Include Recently Deleted (\(p.trashedAvailable))", isOn: $includeTrashed)
                .disabled(p.trashedAvailable == 0)
        }
    }

    @ViewBuilder private func doneView(_ created: Int, _ issues: [ImportIssue]) -> some View {
        Label("Imported \(created) note\(created == 1 ? "" : "s")", systemImage: "checkmark.circle.fill")
            .font(.headline).foregroundStyle(.green)
        if !issues.isEmpty {
            Text("Things to check · \(issues.count)").font(.headline)
            List(Array(issues.enumerated()), id: \.offset) { _, issue in
                HStack {
                    Text("\(Text(issue.noteTitle).bold()) · \(Text(issue.message).foregroundStyle(.secondary))")
                    Spacer()
                    if let id = issue.noteId { Button("Open") { open(id) }.buttonStyle(.link) }
                }
            }
            .listStyle(.bordered)
        }
        secondary("Run the import again later to bring in only new notes.")
    }

    // MARK: Footer

    @ViewBuilder private var footer: some View {
        switch model.step {
        case .running:
            Spacer()
            Button("Cancel") { model.cancel() }.keyboardShortcut(.cancelAction)
        case .done:
            Button("Show Import Log") {
                Task { let id = await model.saveLog(); if !id.isEmpty { open(id) } }
            }
            Spacer()
            Button("Done") { dismiss() }.keyboardShortcut(.defaultAction)
        default:
            if showsPreview {
                Button("Back") {
                    continued = false
                    // Apple Notes reads again, so Connect shows what is there now.
                    Task { await model.reset(); await connect() }
                }
            }
            Spacer()
            Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
            if showsPreview, let p = found {
                let total = Int(p.notes) + (includeTrashed ? Int(p.trashedAvailable) : 0)
                // ponytail: alreadyImported also counts Recently Deleted, so the label can be low by those.
                Button("Import \(count(max(total - Int(p.alreadyImported), 0), "Note"))") { start() }
                    .keyboardShortcut(.defaultAction).disabled(total == 0)
            } else if tab == .appleNotes {
                Button("Continue") { continued = true }
                    .keyboardShortcut(.defaultAction).disabled(found == nil)
            }
        }
    }

    // MARK: Actions

    private var rootName: String { tab == .appleNotes ? "From Apple Notes" : "From \(folderName)" }

    private func start() {
        let options = ImportOptionsRecord(rootName: atTopLevel ? nil : rootName, keepDates: keepDates,
                                          includeTrashed: tab == .appleNotes && includeTrashed)
        Task { await model.run(options: options) }
    }

    /// Apple Notes connects by itself; a folder waits to be chosen.
    private func connect() async {
        guard tab == .appleNotes else { return }
        await scanning { await model.connectAppleNotes() }
        // The sheet closed while the scan ran: don't leave the notes held in the session.
        if Task.isCancelled { await model.reset() }
    }

    private func scanning(_ work: () async -> Void) async {
        guard !busy else { return }
        busy = true
        await work()
        busy = false
    }

    private func open(_ id: String) {
        dismiss()
        library.openRequest = id  // RootView shows it
    }

    // MARK: Pieces

    private func count(_ n: Int, _ noun: String) -> String { "\(n.formatted()) \(noun)\(n == 1 ? "" : "s")" }

    private func secondary(_ text: String) -> some View {
        Text(text).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
    }

    private func tile(_ n: UInt32, _ noun: String, plural: Bool = true) -> some View {
        let what = plural && n != 1 ? noun + "s" : noun
        return GroupBox {
            VStack(alignment: .leading) { Text(n.formatted()).font(.title2.bold()); secondary(what) }
                .frame(maxWidth: .infinity, alignment: .leading).padding(4)
        }
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder private var errorText: some View {
        if let e = model.error { Text(e).foregroundStyle(.red).textSelection(.enabled) }
    }

    @ViewBuilder private func fallbackLink(_ title: String) -> some View {
        if model.offersMarkdownExport, tab == .appleNotes {
            Button(title) { tab = .markdown }.buttonStyle(.link).disabled(busy)
        }
    }
}
