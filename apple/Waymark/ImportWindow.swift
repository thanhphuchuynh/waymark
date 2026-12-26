import SwiftUI
import WaymarkKit

/// File › Import…: Apple Notes, Inkdrop, an Obsidian vault or a folder of Markdown, through
/// Connect → Preview → Done.
struct ImportWindow: View {
    private enum Tab: String, CaseIterable {
        case appleNotes = "Apple Notes", inkdrop = "Inkdrop", obsidian = "Obsidian vault", markdown = "Markdown files"
    }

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
    @State private var address = "http://localhost:19840"
    @State private var user = ""
    /// Only here, and only until Inkdrop let us in or another source is chosen.
    @State private var password = ""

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
        .background(MayQuit())
        .task { await connect() }
        .onChange(of: tab) {
            (continued, includeTrashed, password) = (false, false, "")
            Task { await model.reset(); await connect() }
        }
        .onChange(of: model.error) { if let e = model.error { announce(e) } }
        .onChange(of: isDone) {
            guard case .done(let created, let issues) = model.step else { return }
            announce(issues.first { $0.isStop }.map { "\($0.noteTitle). \($0.words)" }
                ?? (["Imported \(count(created, "new note"))."] + whyNotAll).joined(separator: " "))
        }
        .onDisappear {
            password = ""
            model.cancel(unseen: true)  // the window was closed in the middle
            Task { await model.reset() }
        }
    }

    // MARK: Steps

    private var isRunning: Bool { if case .running = model.step { true } else { false } }
    private var isDone: Bool { if case .done = model.step { true } else { false } }
    private var found: ImportPreview? { if case .preview(let p) = model.step { p } else { nil } }
    private var showsPreview: Bool { found != nil && (tab != .appleNotes || continued) }

    private var stepsRow: some View {
        let at = isDone ? 2 : showsPreview || isRunning ? 1 : 0
        return HStack(spacing: 18) {
            ForEach(Array([tab == .appleNotes || tab == .inkdrop ? "Connect" : "Choose", "Preview", "Done"].enumerated()), id: \.offset) { i, name in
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
            switch tab {
            case .appleNotes: appleConnect
            case .inkdrop: inkdropConnect
            case .obsidian: vaultChoose
            case .markdown: markdownChoose
            }
        }
    }

    @ViewBuilder private var appleConnect: some View {
        secondary("Reads your notes from Apple Notes on this Mac. Notes only on your iPhone need to be in iCloud first.")
        if busy {
            working("Looking for Apple Notes…")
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

    @ViewBuilder private var inkdropConnect: some View {
        secondary("Waymark reads your notes from Inkdrop's local server, so notebooks, tags, statuses, pinned notes and images all come across. Inkdrop must be open on this Mac.")
        GroupBox {
            VStack(alignment: .leading, spacing: 6) {
                Text("In Inkdrop, once:").bold()
                secondary("1. Open Preferences and turn on the local HTTP server.\n2. Set a username and password, then restart Inkdrop.")
                Link("How to turn on Inkdrop's server", destination: URL(string: "https://developers.inkdrop.app/data-access/local-http-server")!)
            }
            .frame(maxWidth: .infinity, alignment: .leading).padding(4)
        }
        // Not disabled while it connects: that would take the focus out of the password.
        Form {
            // Said again for VoiceOver: a form shows a field's title beside it, and tells it nothing.
            TextField("Address", text: $address).accessibilityLabel("Address")
            TextField("Username", text: $user).accessibilityLabel("Username")
            SecureField("Password", text: $password).accessibilityLabel("Password")
        }
        .formStyle(.columns)
        if busy { working("Reading your notes from Inkdrop…") }
        errorText
        Spacer()
        HStack(spacing: 4) {
            secondary("Can't run the server?")
            Button("Import an exported Markdown folder instead") { tab = .markdown }.buttonStyle(.link).disabled(busy)
        }
    }

    @ViewBuilder private var vaultChoose: some View {
        secondary("Choose the vault's folder. Its folders become notebooks, and tags, links and images come across.")
        folderButton("Choose Vault…")
        errorText
    }

    @ViewBuilder private func folderButton(_ title: String) -> some View {
        Button(title) {
            guard let url = chooseFolder() else { return }
            Task { await scanning { await model.chooseMarkdownFolder(url) } }
        }
        .disabled(busy)
        if busy { working("Reading the folder…") }
    }

    @ViewBuilder private var markdownChoose: some View {
        secondary("Import a folder of Markdown files. Subfolders become notebooks, and tags and images come across.")
        folderButton("Choose Folder…")
        secondary("Or add single .md or .txt files to the selected notebook. You can also drop them on the note list.")
        Button("Choose Files…") { if chooseAndImport(into: browser) { dismiss() } }.disabled(busy)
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
        if let version = model.source?.version {
            Label("Connected to Inkdrop \(shortVersion(version)) · \(count(Int(p.notes), "note")) found", systemImage: "checkmark.circle.fill")
                .foregroundStyle(.green)
        }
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
        Picker("Put the notebooks", selection: $atTopLevel) {
            Text("Inside a notebook called \(Text(rootName).bold())").tag(false)
            Text("At the top level, next to my notebooks").tag(true)
        }
        .pickerStyle(.radioGroup)
        Toggle("Keep created and edited dates", isOn: $keepDates)
        if tab == .appleNotes {
            Toggle("Include Recently Deleted (\(p.trashedAvailable))", isOn: $includeTrashed)
                .disabled(p.trashedAvailable == 0)
        } else if p.trashedAvailable > 0 {
            Toggle("Include notes in Inkdrop's Trash (\(p.trashedAvailable))", isOn: $includeTrashed)
        }
        if p.alreadyImported > 0 {
            let new = newNotes(p)
            let added = new == 0 ? "There are no new ones." : "Only the \(count(new, "new note")) \(new == 1 ? "is" : "are") added."
            secondary(Text("\(Text("Already imported \(p.alreadyImported.formatted()) of these.").bold()) \(added) Notes you changed in Waymark are never overwritten."))
        }
        // Files that can't be read: with nothing new to import, this is the only place to say so.
        toCheck(model.source?.issues ?? [], rest: "more")
    }

    // ponytail: how much of the trash is already here isn't known, so the number can be high by that.
    private func newNotes(_ p: ImportPreview) -> Int {
        Int(p.notes) - Int(p.alreadyImported) + (includeTrashed ? Int(p.trashedAvailable) : 0)
    }

    @ViewBuilder private func doneView(_ created: Int, _ issues: [ImportIssue]) -> some View {
        let cut = model.cancelled || issues.first?.isStop == true
        Label("Imported \(count(created, "new note"))", systemImage: cut ? "exclamationmark.triangle.fill" : "checkmark.circle.fill")
            .font(.headline).foregroundStyle(cut ? .orange : .green)
        ForEach(whyNotAll, id: \.self) { Text($0) }
        toCheck(issues, rest: "more in the import log")
        secondary("Run the import again later to bring in only new notes.")
    }

    @ViewBuilder private func toCheck(_ issues: [ImportIssue], rest: String) -> some View {
        if !issues.isEmpty {
            Text("\(count(issues.count, "thing")) to check").font(.headline)
            List(Array(issues.prefix(200).enumerated()), id: \.offset) { _, issue in
                HStack {
                    Text("\(Text(issue.title).bold()) · \(Text(issue.words).foregroundStyle(.secondary))")
                    Spacer()
                    if let id = issue.noteId { Button("Open") { open(id) }.buttonStyle(.link) }
                }
            }
            .listStyle(.bordered)
            if issues.count > 200 { secondary("and \((issues.count - 200).formatted()) \(rest)") }
        }
    }

    // MARK: Footer

    @ViewBuilder private var footer: some View {
        switch model.step {
        case .running:
            Spacer()
            Button(model.cancelled ? "Cancelling…" : "Cancel") { model.cancel() }
                .keyboardShortcut(.cancelAction).disabled(model.cancelled)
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
                Button("Import \(count(newNotes(p), "Note"))") { start() }
                    .keyboardShortcut(.defaultAction).disabled(newNotes(p) == 0)
            } else if tab == .appleNotes {
                Button("Continue") { continued = true }
                    .keyboardShortcut(.defaultAction).disabled(found == nil)
            } else if tab == .inkdrop {
                Button("Continue") { connectInkdrop() }
                    .keyboardShortcut(.defaultAction).disabled(busy || address.isEmpty || user.isEmpty || password.isEmpty)
            }
        }
    }

    // MARK: Actions

    private var rootName: String { model.source?.rootName ?? "" }

    private func start() {
        let options = ImportOptionsRecord(rootName: atTopLevel ? nil : rootName, keepDates: keepDates,
                                          includeTrashed: includeTrashed)
        Task { await model.run(options: options) }
    }

    /// Apple Notes connects by itself; the others wait to be asked.
    private func connect() async {
        guard tab == .appleNotes else { return }
        await scanning { await model.connectAppleNotes() }
    }

    private func connectInkdrop() {
        Task {
            await scanning { await model.connectInkdrop(address: address, user: user, password: password) }
            if found != nil { password = "" }
        }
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

    /// When done.
    private var whyNotAll: [String] {
        (model.cancelled ? ["Cancelled. The rest wasn't imported."] : [])
            + (model.already > 0 ? ["The other \(model.already.formatted()) \(model.already == 1 ? "was" : "were") already here."] : [])
    }

    /// VoiceOver says it: nothing else tells that it waits, or that the answer came.
    private func announce(_ text: String) {
        var words = AttributedString(text)
        words.accessibilitySpeechAnnouncementPriority = .high
        AccessibilityNotification.Announcement(words).post()
    }

    // MARK: Pieces

    private func working(_ what: String) -> some View {
        HStack(spacing: 8) { ProgressView().controlSize(.small); Text(what) }.onAppear { announce(what) }
    }

    /// "5.11.0" → "5.11". A server wrote it: no more than fits.
    private func shortVersion(_ v: String) -> String { String(v.split(separator: ".").prefix(2).joined(separator: ".").prefix(20)) }

    private func count(_ n: Int, _ noun: String) -> String { "\(n.formatted()) \(noun)\(n == 1 ? "" : "s")" }

    private func secondary(_ text: String) -> some View { secondary(Text(verbatim: text)) }

    private func secondary(_ text: Text) -> some View {
        text.foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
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

/// macOS doesn't quit or shut down while a sheet is open. This one is no reason to stay: an import
/// under way ends with its log.
private struct MayQuit: NSViewRepresentable {
    private final class Finder: NSView {
        override func viewDidMoveToWindow() { window?.preventsApplicationTerminationWhenModal = false }
    }
    func makeNSView(context: Context) -> NSView { Finder() }
    func updateNSView(_ view: NSView, context: Context) {}
}
