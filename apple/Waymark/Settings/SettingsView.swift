import SwiftUI
import WaymarkKit

enum SettingsTab: String { case general, editor, sync, spotlight, agents, export }

/// The error's own words: the core's messages are written for people.
func describe(_ error: Error) -> String {
    switch error as? WaymarkError {
    case .VaultInUse: "Waymark is open in another app."
    case .NotFound(let m), .Invalid(let m), .Sync(let m), .Io(let m): m.prefix(1).uppercased() + m.dropFirst()
    case nil: error.localizedDescription
    }
}

struct SettingsView: View {
    @AppStorage("settingsTab") private var tab = SettingsTab.general.rawValue

    var body: some View {
        TabView(selection: $tab) {
            GeneralPane().tabItem { Label("General", systemImage: "gearshape") }.tag(SettingsTab.general.rawValue)
            EditorPane().tabItem { Label("Editor", systemImage: "textformat") }.tag(SettingsTab.editor.rawValue)
            SyncPane().tabItem { Label("Sync", systemImage: "arrow.triangle.2.circlepath") }.tag(SettingsTab.sync.rawValue)
            SpotlightPane().tabItem { Label("Spotlight", systemImage: "magnifyingglass") }.tag(SettingsTab.spotlight.rawValue)
            AgentsPane().tabItem { Label("Agents", systemImage: "sparkle") }.tag(SettingsTab.agents.rawValue)
            ExportPane().tabItem { Label("Export", systemImage: "square.and.arrow.up") }.tag(SettingsTab.export.rawValue)
        }
        .frame(width: 520)
    }
}

struct GeneralPane: View {
    @AppStorage("accent") private var accent = Accent.amber.rawValue
    @AppStorage("showMenuBarIcon") private var showMenuBarIcon = true
    @State private var shortcut = KeyCombo.load(.standard)
    @State private var shortcutError: String?
    var body: some View {
        Form {
            LabeledContent("Accent colour") {
                HStack(spacing: 10) {
                    ForEach(Accent.allCases) { a in
                        Button { accent = a.rawValue } label: {
                            Circle().fill(a.color).frame(width: 20, height: 20)
                                .overlay { if accent == a.rawValue { Circle().stroke(.primary, lineWidth: 2).padding(-3) } }
                        }
                        .buttonStyle(.plain).help(a.rawValue.capitalized).accessibilityLabel(a.rawValue.capitalized)
                    }
                }
            }
            Text("Used for agent marks and the selected note.").font(.caption).foregroundStyle(.secondary)
            Toggle("Show Waymark in the menu bar", isOn: $showMenuBarIcon)
            LabeledContent("Quick note shortcut") {
                ShortcutRecorder(combo: shortcut) { k in
                    if HotKey.shared.register(k, action: { QuickCaptureWindow.toggle() }) {
                        k.save(.standard); shortcut = k; shortcutError = nil
                    } else {
                        shortcutError = "That shortcut is in use by another app."
                    }
                }
            }
            if let shortcutError { Text(shortcutError).font(.caption).foregroundStyle(.red) }
        }
        .formStyle(.grouped)
    }
}

struct EditorPane: View {
    @AppStorage("editorFontSize") private var fontSize = 15.0
    @AppStorage("lineWidth") private var lineWidth = LineWidth.wide.rawValue
    @AppStorage("spellcheck") private var spellcheck = true
    var body: some View {
        Form {
            Stepper("Font size: \(Int(fontSize)) pt", value: $fontSize, in: 12...20)
            Picker("Line width", selection: $lineWidth) {
                ForEach(LineWidth.allCases) { w in Text(w.points.map { "\(w.label) (\(Int($0)) pt)" } ?? w.label).tag(w.rawValue) }
            }
            Toggle("Check spelling while typing", isOn: $spellcheck)
        }
        .formStyle(.grouped)
    }
}

struct SyncPane: View {
    @State private var devices: [DeviceInfo] = []
    @State private var choosing: String?
    @State private var joining = false
    @State private var passphrase = ""
    @State private var confirm = ""
    @State private var recoveryKey: String?
    @State private var error: String?
    @State private var forgetting: DeviceInfo?
    @State private var stopping = false
    @State private var changing = false

    var body: some View {
        Form {
            if let folder = library.sync?.folder {
                Section {
                    LabeledContent("Folder", value: folder)
                    LabeledContent("Status") { SyncStatusView() }
                    HStack {
                        Button("Sync now") { Task { await library.syncNow(); await loadDevices() } }.disabled(library.syncing)
                        Button("Change passphrase…") { changing = true }
                        Spacer()
                        Button("Stop syncing on this Mac", role: .destructive) { stopping = true }
                    }
                }
                Section("Devices") {
                    ForEach(devices, id: \.id) { d in
                        HStack {
                            Text(d.name)
                            if d.thisDevice { Text("This Mac").font(.caption).padding(.horizontal, 6).background(.quaternary, in: Capsule()) }
                            Spacer()
                            Text(noteDate(d.lastSeen, now: .now)).foregroundStyle(.secondary)
                            if !d.thisDevice { Button("Forget…") { forgetting = d } }
                        }
                    }
                }
            } else if let folder = choosing {
                Section(joining ? "Join “\(URL(filePath: folder).lastPathComponent)”" : "Set a passphrase") {
                    if joining {
                        Text("This folder already holds a synced vault.").foregroundStyle(.secondary)
                        Button("Enter its passphrase…") { recoveryKey = nil; error = nil; unlocking = true }
                    } else {
                        Text("Your notes are encrypted with it before they reach the folder. Use at least 8 characters.")
                            .foregroundStyle(.secondary)
                        SecureField("Passphrase", text: $passphrase)
                        SecureField("Confirm passphrase", text: $confirm)
                        Button("Turn on sync") { setUp(folder) }.disabled(passphrase.isEmpty || passphrase != confirm)
                    }
                    Button("Cancel") { choosing = nil }
                }
            } else {
                Section {
                    Text("Notes stay on this Mac. To share them, encrypted, with your other computers, choose a folder you already sync: iCloud Drive, Dropbox or Syncthing.")
                        .foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                    Button("Choose a folder…", action: choose)
                }
            }
            if let error { Text(error).foregroundStyle(.red) }
        }
        .formStyle(.grouped)
        .task(id: library.sync?.folder) { await loadDevices() }
        .sheet(item: Binding(get: { recoveryKey.map(Key.init) }, set: { if $0 == nil { recoveryKey = nil } })) { RecoveryKeySheet(key: $0.value) }
        .sheet(isPresented: $unlocking) { UnlockView(folder: choosing ?? "") { choosing = nil } }
        .sheet(isPresented: $changing) { ChangePassphraseSheet() }
        .confirmationDialog(forgetting.map { "Forget “\($0.name)”?" } ?? "", isPresented: Binding(get: { forgetting != nil }, set: { if !$0 { forgetting = nil } })) {
            Button("Forget", role: .destructive) {
                if let d = forgetting { Task { try? await library.run { try $0.syncForgetDevice(id: d.id) }; await loadDevices() } }
            }
        } message: { Text("Its files are removed from the sync folder; its notes stay.") }
        .confirmationDialog("Stop syncing on this Mac?", isPresented: $stopping) {
            Button("Stop syncing", role: .destructive) {
                Task { try? await library.run { try $0.syncDisconnect() }; await library.refresh() }
            }
        } message: { Text("Your notes stay on this Mac. The sync folder and your other computers aren’t changed.") }
    }

    @State private var unlocking = false
    private struct Key: Identifiable { let value: String; var id: String { value } }

    private func choose() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        panel.prompt = "Choose"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        let path = url.path
        error = nil
        Task {
            joining = (try? await library.run { $0.syncInspect(folder: path) }) ?? false
            choosing = path
        }
    }

    private func setUp(_ folder: String) {
        let p = passphrase
        Task {
            do {
                recoveryKey = try await library.run { try $0.syncSetup(folder: folder, passphrase: p) }
                passphrase = ""; confirm = ""; choosing = nil
                library.markStarted()
                await library.refresh()
                await library.syncNow()
            } catch { self.error = describe(error) }
        }
    }

    private func loadDevices() async {
        devices = library.sync?.folder == nil ? [] : (try? await library.run { try $0.syncDevices() }) ?? []
    }
}

struct ChangePassphraseSheet: View {
    @Environment(\.dismiss) private var dismiss
    @State private var old = ""
    @State private var new = ""
    @State private var confirm = ""
    @State private var error: String?
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Change passphrase").font(.title3.weight(.semibold))
            SecureField("Current passphrase", text: $old)
            SecureField("New passphrase", text: $new)
            SecureField("Confirm new passphrase", text: $confirm)
            Text("Your other computers will ask for the new one.").font(.caption).foregroundStyle(.secondary)
            if let error { Text(error).foregroundStyle(.red) }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Change") {
                    let (o, n) = (old, new)
                    Task {
                        do { try await library.run { try $0.changePassphrase(old: o, new: n) }; dismiss() }
                        catch { self.error = describe(error) }
                    }
                }
                .keyboardShortcut(.defaultAction).disabled(new.isEmpty || new != confirm)
            }
        }
        .textFieldStyle(.roundedBorder).padding(20).frame(width: 380)
    }
}

struct AgentsPane: View {
    private var helper: String { Bundle.main.bundleURL.appending(path: "Contents/Helpers/waymark-mcp").path }
    var body: some View {
        Form {
            Section {
                Text("Agents can reach Waymark while it’s open.")
                Text("When Waymark is closed, agents open your notes directly.").foregroundStyle(.secondary)
            }
            Section("Connect Claude Code") {
                CopyBlock(text: "claude mcp add waymark -- \"\(helper)\"")
            }
            Section("Any MCP client") {
                CopyBlock(text: "{\n  \"mcpServers\": {\n    \"waymark\": { \"command\": \"\(helper)\" }\n  }\n}")
            }
        }
        .formStyle(.grouped)
    }
}

struct CopyBlock: View {
    let text: String
    var body: some View {
        HStack(alignment: .top) {
            Text(text).font(.system(.callout, design: .monospaced)).textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button("Copy") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(text, forType: .string)
            }
        }
    }
}

struct ExportPane: View {
    @State private var mirror: String?
    @State private var result: String?
    @State private var keepUpToDate = false
    var body: some View {
        Form {
            Section {
                Text("Write every note as a Markdown file, in folders named after your notebooks.").foregroundStyle(.secondary)
                Toggle("Keep this folder up to date", isOn: $keepUpToDate).disabled(mirror != nil)
                Button("Export as Markdown…", action: export)
                if let result { Text(result).foregroundStyle(.secondary) }
            }
            if let mirror {
                Section("Kept up to date") {
                    HStack {
                        Text(mirror)
                        Spacer()
                        Button("Stop") { Task { try? await library.run { try $0.exportStopMirror() }; await load() } }
                    }
                }
            }
        }
        .formStyle(.grouped)
        .task { await load() }
    }

    private func load() async { mirror = try? await library.run { $0.exportStatus() } }

    private func export() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        panel.prompt = "Export"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        let (path, keep) = (url.path, keepUpToDate)
        Task {
            do {
                let r = try await library.run { try $0.exportMarkdown(folder: path, mirror: keep) }
                result = r.written == 1 ? "Exported 1 note" : "Exported \(r.written) notes"
            } catch { result = describe(error) }
            await load()
        }
    }
}
