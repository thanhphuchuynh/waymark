import SwiftUI
import WaymarkKit

enum SettingsTab: String { case general, editor, recording, sync, spotlight, agents, export }

struct SettingsView: View {
    @AppStorage("settingsTab") private var tab = SettingsTab.general.rawValue

    var body: some View {
        TabView(selection: $tab) {
            GeneralPane().tabItem { Label("General", systemImage: "gearshape") }.tag(SettingsTab.general.rawValue)
            EditorPane().tabItem { Label("Editor", systemImage: "textformat") }.tag(SettingsTab.editor.rawValue)
            RecordingPane().tabItem { Label("Recording", systemImage: "mic") }.tag(SettingsTab.recording.rawValue)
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
            Picker("Daily note template", selection: Binding(
                get: { library.dailyTemplate },
                set: { id in Task { await library.setDailyTemplate(id) } })) {
                ForEach(library.dailyTemplateChoices, id: \.id) { Text($0.title).tag($0.id) }
            }
            Text("Used by Today's Note. It follows you to your other devices.").font(.caption).foregroundStyle(.secondary)
            LockedNotesSection()
        }
        .formStyle(.grouped)
    }
}

/// Settings › General › Locked Notes (ruling 21).
private struct LockedNotesSection: View {
    @State private var changing = false
    @State private var unlocking = false
    @State private var merging = false
    @State private var error: String?

    var body: some View {
        let lock = library.lock
        Section("Locked Notes") {
            Toggle("Use Touch ID", isOn: Binding(get: { library.useTouchID }, set: { on in Task { await library.setTouchID(on) } }))
                .disabled(!library.biometrics.available)
            if lock.setUp {
                LabeledContent("Lock password") {
                    Button("Change Password…") { changing = true }
                    Button("Lock Now") { Task { await library.lockNow() } }.disabled(!lock.unlocked)
                }
                if lock.keys.count == 2 {
                    LabeledContent("Two lock passwords are in use") {
                        // Both keys must be held: the other password first if not.
                        Button("Merge") { if lock.keys.allSatisfy(\.unlocked) { merging = true } else { unlocking = true } }
                    }
                }
            } else {
                Text("Lock a note from the Note menu to set a lock password.").foregroundStyle(.secondary)
            }
            if let error { Text(error).foregroundStyle(.red) }
        }
        .sheet(isPresented: $changing) { ChangeLockPasswordSheet() }
        .sheet(isPresented: $unlocking) {
            UnlockSheet { ok in
                unlocking = false
                if ok { if library.lock.keys.allSatisfy(\.unlocked) { merging = true } else { error = "Enter the other lock password too to merge." } }
            }
        }
        .alert("Merge lock passwords?", isPresented: $merging) {
            Button("Cancel", role: .cancel) {}
            Button("Merge") {
                error = nil
                Task { do { try await library.mergeLockKeys() } catch { self.error = describe(error) } }
            }
        } message: {
            Text("Notes locked with the newer password move to the older one\(hintText(lock.keys.first)). The newer password stops working, and so does its lock recovery key: keep the older one's.")
        }
    }

    private func hintText(_ key: LockKeyInfo?) -> String { key?.hint.map { " (hint: \($0))" } ?? "" }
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

private enum SyncMode { case folder, server }

struct SyncPane: View {
    @State private var mode = SyncMode.folder
    @State private var devices: [DeviceInfo] = []
    @State private var choosing: String?
    @State private var joining = false
    @State private var passphrase = ""
    @State private var confirm = ""
    @State private var error: String?
    @State private var forgetting: DeviceInfo?
    @State private var stopping = false
    @State private var changing = false

    var body: some View {
        Form {
            Picker("Sync with", selection: $mode) {
                Text("Folder").tag(SyncMode.folder)
                Text("Waymark server").tag(SyncMode.server)
            }
            .pickerStyle(.segmented).labelsHidden()
            if mode == .server {
                ServerSyncSections()
            } else if library.sync?.server != nil {
                Section {
                    Text("This Mac syncs with a Waymark server. Sign out of this Mac first to sync with a folder.")
                        .foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                }
            } else if let folder = library.sync?.folder {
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
                        Button("Enter its passphrase…") { error = nil; unlocking = true }
                    } else {
                        Text("Your notes are encrypted with it before they reach the folder. Use at least 8 characters.")
                            .foregroundStyle(.secondary)
                        SecureField("Passphrase", text: $passphrase)
                        SecureField("Confirm passphrase", text: $confirm)
                        Button("Turn on sync") { setUp(folder) }
                            .disabled(passphrase.isEmpty || passphrase != confirm || library.recoveryKeyComing || library.pendingRecoveryKey != nil)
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
        .task(id: devicesOf) { await loadDevices() }
        .onChange(of: library.sync?.server, initial: true) { _, server in if server != nil { mode = .server } }
        .sheet(item: Binding(get: { library.pendingRecoveryKey.map(Key.init) }, set: { if $0 == nil { library.recoveryKeySaved() } })) {
            keySheet($0.value).interactiveDismissDisabled()
        }
        .sheet(isPresented: $unlocking) { UnlockView(folder: choosing ?? "") { choosing = nil } }
        .sheet(isPresented: $changing) { ChangePassphraseSheet() }
        .confirmationDialog(forgetting.map { "Forget “\($0.name)”?" } ?? "", isPresented: Binding(get: { forgetting != nil }, set: { if !$0 { forgetting = nil } })) {
            Button("Forget", role: .destructive) {
                if let d = forgetting { forget(d) }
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

    @ViewBuilder private func keySheet(_ key: String) -> some View {
        if mode == .server {
            RecoveryKeySheet(key: key, note: "Save this recovery key. Waymark can't show it again.")
        } else {
            RecoveryKeySheet(key: key)
        }
    }

    /// Changes after the first round too: this Mac is in the folder only then.
    private var devicesOf: String { "\(library.sync?.folder ?? "")|\(library.sync?.lastSync == nil)" }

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
        error = nil
        Task {
            do {
                try await library.setUpSync(folder: folder, passphrase: p)
                passphrase = ""; confirm = ""; choosing = nil
            } catch { self.error = describe(error) }
        }
    }

    /// A whole sync round. Its error says why the device stays, or what of it couldn't be read.
    private func forget(_ d: DeviceInfo) {
        error = nil
        Task {
            do { try await library.runNetwork { try $0.syncForgetDevice(id: d.id) } } catch { self.error = describe(error) }
            await loadDevices()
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

/// The "Waymark server" half of the Sync pane: the sign-in form, or the signed-in account.
private struct ServerSyncSections: View {
    @State private var server = ""
    @State private var user = ""
    @State private var password = ""
    @State private var setupCode = ""
    @State private var confirmation = ""
    @State private var firstSignIn = false
    @State private var devices: [DeviceInfo] = []
    @State private var error: String?
    @State private var notice: String?
    @State private var busy = false
    @State private var revoking: DeviceInfo?
    @State private var leaving = false
    @State private var changing = false
    @State private var forgot = false

    private var signedOut: Bool { isSignedOut(library.sync) }
    /// A locked folder can't be moved: signing in would leave it behind.
    private var folderLocked: Bool { library.sync?.folder != nil && library.sync?.locked == true }

    var body: some View {
        Group {
            if library.sync?.server != nil, !signedOut { account } else { signIn }
            if let notice { Text(notice).foregroundStyle(.secondary) }
            if let error { Text(error).foregroundStyle(.red) }
        }
        .onChange(of: library.sync?.server, initial: true) {
            server = library.sync?.server ?? server
            user = library.sync?.user ?? user
        }
        .task(id: library.sync?.server) { await loadDevices() }
        .sheet(isPresented: $changing) { ChangePasswordSheet() }
        .sheet(isPresented: $forgot) {
            ForgotPasswordSheet(server: server, user: user) { notice = "Password changed. Use the new one from now on." }
        }
        .confirmationDialog(revoking.map { "Sign out “\($0.name)”?" } ?? "", isPresented: Binding(get: { revoking != nil }, set: { if !$0 { revoking = nil } })) {
            Button("Sign Out", role: .destructive) {
                if let d = revoking { act { try $0.serverRevokeDevice(id: d.id) } }
            }
        } message: { Text("It stops syncing and its files are removed from the server; its notes stay.") }
        .confirmationDialog("Sign out of this Mac?", isPresented: $leaving) {
            Button("Sign Out", role: .destructive) { act { try $0.syncDisconnect() } }
        } message: { Text("Your notes stay on this Mac. The server and your other devices aren’t changed.") }
    }

    @ViewBuilder private var account: some View {
        Section {
            LabeledContent("Server", value: library.sync?.server ?? "")
            LabeledContent("Username", value: library.sync?.user ?? "")
            LabeledContent("Status") {
                TimelineView(.periodic(from: .now, by: 30)) { context in
                    let line = syncLine(library.sync, folderExists: true, syncing: library.syncing, now: context.date)
                    Text("\(line.title) · \(line.detail)")
                }
            }
            HStack {
                Button("Sync Now") { Task { await library.syncNow(); await loadDevices() } }.disabled(library.syncing)
                Button("Change Password…") { notice = nil; changing = true }
                // ponytail: no "Show Recovery Key…": the key is made once at setup and kept only until it is said to be saved.
                // It would need the key kept (wrapped by the password) in vault.json.
                Spacer()
                Button("Sign Out of This Mac", role: .destructive) { leaving = true }
            }
            Button("Forgot password?") { notice = nil; forgot = true }.buttonStyle(.link)
        }
        Section("Devices") {
            ForEach(devices, id: \.id) { d in
                HStack {
                    Text(d.name)
                    if d.thisDevice { Text("This Mac").font(.caption).padding(.horizontal, 6).background(.quaternary, in: Capsule()) }
                    Spacer()
                    Text(noteDate(d.lastSeen, now: .now)).foregroundStyle(.secondary)
                    if !d.thisDevice { Button("Sign Out") { revoking = d } }
                }
            }
        }
    }

    @ViewBuilder private var signIn: some View {
        Section {
            if signedOut { Text("This Mac was signed out. Sign in again to keep syncing.") }
            TextField("Server", text: $server, prompt: Text("https://notes.example.com"))
            TextField("Username", text: $user)
            SecureField("Password", text: $password).onSubmit(submit)
            DisclosureGroup("First sign-in on a new account?", isExpanded: $firstSignIn) {
                TextField("Setup code", text: $setupCode)
                if !setupCode.isEmpty {
                    SecureField("Confirm password", text: $confirmation).onSubmit(submit)
                    if !confirmation.isEmpty, confirmation != password {
                        Text("Passwords don't match").font(.caption).foregroundStyle(.red)
                    }
                }
                Text("The password you enter becomes the account’s password: use at least 12 characters.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            Text("One password signs you in and unlocks your notes. The server never receives it and can't read your notes.")
                .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
        Section {
            if folderLocked {
                Text("Unlock your sync folder first (choose Folder), so it can move to the server.")
                    .foregroundStyle(.secondary)
            } else if library.sync?.folder != nil {
                Text("This Mac syncs through a folder now. Signing in moves your vault to the server and leaves the folder as it is. Your other computers move when they sign in.")
                    .foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                Button(library.sync?.folder == nil ? "Sign In" : "Sign In and Move Vault", action: submit).disabled(!canSignIn)
                if busy { ProgressView().controlSize(.small) }
                Spacer()
                Button("Forgot password?") { notice = nil; forgot = true }.buttonStyle(.link)
                    .disabled(server.isEmpty || user.isEmpty)
                if signedOut { Button("Sign Out of This Mac", role: .destructive) { leaving = true } }
            }
            // A new account's key came, but this Mac isn't signed in to it.
            if !signedOut, let e = library.sync?.error { Text(e).foregroundStyle(.red) }
        }
    }

    private var canSignIn: Bool {
        !busy && !folderLocked && !server.isEmpty && !user.isEmpty && !password.isEmpty
            && (setupCode.isEmpty || password.unicodeScalars.count >= 12 && password == confirmation)
    }

    private func submit() {
        guard canSignIn else { return }
        let (url, name, pass, code) = (server, user, password, setupCode.isEmpty ? nil : setupCode)
        busy = true; error = nil; notice = nil
        Task {
            do {
                try await library.signInToServer(url: url, user: name, password: pass, setupCode: code)
                password = ""; setupCode = ""; confirmation = ""
                await loadDevices()
            } catch { self.error = describe(error) }
            busy = false
        }
    }

    private func act(_ body: @escaping @Sendable (Session) throws -> Void) {
        error = nil
        Task {
            do { try await library.runNetwork(body) } catch { self.error = describe(error) }
            await library.refresh()
            await loadDevices()
        }
    }

    private func loadDevices() async {
        guard library.sync?.server != nil, !signedOut else { devices = []; return }
        do { devices = try await library.runNetwork { try $0.serverDevices() } } catch { self.error = describe(error) }
    }
}

private struct ChangePasswordSheet: View {
    @Environment(\.dismiss) private var dismiss
    @State private var old = ""
    @State private var new = ""
    @State private var confirm = ""
    @State private var signOutOthers = false
    @State private var error: String?
    @State private var busy = false
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Change password").font(.title3.weight(.semibold))
            SecureField("Current password", text: $old)
            SecureField("New password (at least 12 characters)", text: $new)
            SecureField("Confirm new password", text: $confirm)
            Toggle("Sign out my other devices", isOn: $signOutOthers)
            if let error { Text(error).foregroundStyle(.red) }
            HStack {
                if busy { ProgressView().controlSize(.small) }
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction).disabled(busy)
                Button("Change") {
                    let (o, n, out) = (old, new, signOutOthers)
                    busy = true; error = nil
                    Task {
                        do { try await library.runNetwork { try $0.serverChangePassword(old: o, new: n, signOutOthers: out) }; dismiss() }
                        catch { self.error = describe(error) }
                        busy = false
                    }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(busy || old.isEmpty || new.unicodeScalars.count < 12 || new != confirm)
            }
        }
        .textFieldStyle(.roundedBorder).padding(20).frame(width: 380)
    }
}

private struct ForgotPasswordSheet: View {
    let server: String
    let user: String
    let done: () -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var recoveryKey = ""
    @State private var new = ""
    @State private var confirm = ""
    @State private var code = ""
    @State private var error: String?
    @State private var busy = false
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Forgot password").font(.title3.weight(.semibold))
            Text("Set a new password for \(user) with your recovery key.").foregroundStyle(.secondary)
            TextField("Recovery key", text: $recoveryKey)
            SecureField("New password (at least 12 characters)", text: $new)
            SecureField("Confirm new password", text: $confirm)
            TextField("Admin code (optional)", text: $code)
            Text("A Mac that isn’t signed in needs a code from the server’s admin.")
                .font(.caption).foregroundStyle(.secondary)
            if let error { Text(error).foregroundStyle(.red) }
            HStack {
                if busy { ProgressView().controlSize(.small) }
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction).disabled(busy)
                Button("Set Password") {
                    let (url, name, key, pass, c) = (server, user, recoveryKey, new, code.isEmpty ? nil : code)
                    busy = true; error = nil
                    Task {
                        do {
                            try await library.runNetwork { try $0.serverResetPassword(url: url, user: name, recoveryKey: key, new: pass, code: c) }
                            done()
                            dismiss()
                        } catch { self.error = describe(error) }
                        busy = false
                    }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(busy || recoveryKey.isEmpty || new.unicodeScalars.count < 12 || new != confirm)
            }
        }
        .textFieldStyle(.roundedBorder).padding(20).frame(width: 400)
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
            Section {
                Toggle("Let agents see Personal notes", isOn: Binding(
                    get: { library.agentsSeePersonal },
                    set: { on in Task { await library.setAgentsSeePersonal(on) } }))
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
