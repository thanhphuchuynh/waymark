import SwiftUI
import WaymarkKit

/// The Mac's "Waymark server" sync pane: the sign-in form, or the signed-in account.
/// No folder sync on the phone.
struct SyncSettings: View {
    let library: Library
    @State private var devices: [DeviceInfo] = []
    @State private var error: String?
    @State private var notice: String?
    @State private var revoking: DeviceInfo?
    @State private var leaving = false
    @State private var changing = false
    @State private var forgot = false

    private var signedOut: Bool { isSignedOut(library.sync) }

    var body: some View {
        Form {
            if library.sync?.server != nil, !signedOut {
                account
            } else {
                if signedOut { Section { Text("This iPhone was signed out. Sign in again to keep syncing.") } }
                ServerSignInForm(library: library)
                if signedOut { Section { Button("Sign Out of This iPhone", role: .destructive) { leaving = true } } }
            }
            if let notice { Section { Text(notice).foregroundStyle(.secondary) } }
            if let error { Section { Text(error).foregroundStyle(.red) } }
        }
        .navigationTitle("Sync")
        // Signing in again keeps the server URL: key on the signed-out state too, or the list stays empty.
        .task(id: "\(library.sync?.server ?? "")|\(signedOut)") { await loadDevices() }
        .sheet(isPresented: $changing) { ChangePasswordSheet(library: library) }
        .sheet(isPresented: $forgot) {
            ForgotPasswordSheet(library: library, server: library.sync?.server ?? "", user: library.sync?.user ?? "") {
                notice = "Password changed. Use the new one from now on."
            }
        }
        .confirmationDialog(revoking.map { "Sign out “\($0.name)”?" } ?? "", isPresented: Binding(get: { revoking != nil }, set: { if !$0 { revoking = nil } }),
                            titleVisibility: .visible) {
            Button("Sign Out", role: .destructive) {
                if let d = revoking { act { try $0.serverRevokeDevice(id: d.id) } }
            }
        } message: { Text("It stops syncing and its files are removed from the server; its notes stay.") }
        .confirmationDialog("Sign out of this iPhone?", isPresented: $leaving, titleVisibility: .visible) {
            Button("Sign Out", role: .destructive) { act { try $0.syncDisconnect() } }
        } message: { Text("Your notes stay on this iPhone. The server and your other devices aren’t changed.") }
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
            Button("Sync Now") { Task { await library.syncNow(); await loadDevices() } }.disabled(library.syncing)
            Button("Change Password…") { notice = nil; changing = true }
            Button("Forgot password?") { notice = nil; forgot = true }
        }
        Section("Devices") {
            ForEach(devices, id: \.id) { d in
                HStack {
                    VStack(alignment: .leading) {
                        Text(d.name)
                        Text(noteDate(d.lastSeen, now: .now)).font(.caption).foregroundStyle(.secondary)
                    }
                    if d.thisDevice { Text("This iPhone").font(.caption).padding(.horizontal, 6).background(.quaternary, in: Capsule()) }
                    Spacer()
                    if !d.thisDevice { Button("Sign Out") { revoking = d }.buttonStyle(.borderless) }
                }
            }
        }
        Section { Button("Sign Out of This iPhone", role: .destructive) { leaving = true } }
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

/// Sign in to a Waymark server: the Join screen and Settings › Sync when signed out.
struct ServerSignInForm: View {
    let library: Library
    @State private var server = ""
    @State private var user = ""
    @State private var password = ""
    @State private var setupCode = ""
    @State private var confirmation = ""
    @State private var deviceName = savedDeviceName()
    @State private var firstSignIn = false
    @State private var error: String?
    @State private var notice: String?
    @State private var busy = false
    @State private var forgot = false

    var body: some View {
        Section {
            TextField("Server", text: $server, prompt: Text("https://notes.example.com"))
                .textContentType(.URL).keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
            TextField("Username", text: $user)
                .textContentType(.username).textInputAutocapitalization(.never).autocorrectionDisabled()
            SecureField("Password", text: $password).textContentType(setupCode.isEmpty ? .password : .newPassword).onSubmit(submit)
            DisclosureGroup("First sign-in on a new account?", isExpanded: $firstSignIn) {
                TextField("Setup code", text: $setupCode).textInputAutocapitalization(.never).autocorrectionDisabled()
                if !setupCode.isEmpty {
                    SecureField("Confirm password", text: $confirmation).textContentType(.newPassword).onSubmit(submit)
                    if !confirmation.isEmpty, confirmation != password {
                        Text("Passwords don't match").font(.caption).foregroundStyle(.red)
                    }
                }
                Text("The password you enter becomes the account’s password: use at least 12 characters.")
                    .font(.caption).foregroundStyle(.secondary)
            }
        } footer: {
            Text("One password signs you in and unlocks your notes. The server never receives it and can't read your notes.")
        }
        Section {
            TextField("Device name", text: $deviceName)
        } footer: {
            Text("Your other devices show this iPhone by this name.")
        }
        Section {
            HStack {
                Button("Sign In", action: submit).disabled(!canSignIn)
                if busy { Spacer(); ProgressView() }
            }
            Button("Forgot password?") { notice = nil; forgot = true }.disabled(server.isEmpty || user.isEmpty)
            if let notice { Text(notice).foregroundStyle(.secondary) }
            if let error { Text(error).foregroundStyle(.red) }
        }
        .onAppear {
            server = library.sync?.server ?? server
            user = library.sync?.user ?? user
        }
        .sheet(isPresented: $forgot) {
            ForgotPasswordSheet(library: library, server: server, user: user) { notice = "Password changed. Use the new one from now on." }
        }
    }

    private var canSignIn: Bool {
        !busy && !server.isEmpty && !user.isEmpty && !password.isEmpty
            && (setupCode.isEmpty || password.unicodeScalars.count >= 12 && password == confirmation)
    }

    private func submit() {
        guard canSignIn else { return }
        let (url, name, pass, code) = (server, user, password, setupCode.isEmpty ? nil : setupCode)
        let trimmed = deviceName.trimmingCharacters(in: .whitespacesAndNewlines)
        let device = trimmed.isEmpty ? "iPhone" : trimmed
        busy = true; error = nil; notice = nil
        Task {
            do {
                // The runtime reads the device name when the vault opens, and signing in sends it.
                if device != savedDeviceName() {
                    try await library.reopen(options: phoneOptions(deviceName: device))
                    UserDefaults.standard.set(device, forKey: "deviceName")
                }
                try await library.signInToServer(url: url, user: name, password: pass, setupCode: code)
                password = ""; setupCode = ""; confirmation = ""
            } catch { self.error = describe(error) }
            busy = false
        }
    }
}

private struct ChangePasswordSheet: View {
    let library: Library
    @Environment(\.dismiss) private var dismiss
    @State private var old = ""
    @State private var new = ""
    @State private var confirm = ""
    @State private var signOutOthers = false
    @State private var error: String?
    @State private var busy = false
    var body: some View {
        NavigationStack {
            Form {
                SecureField("Current password", text: $old)
                SecureField("New password (at least 12 characters)", text: $new).textContentType(.newPassword)
                SecureField("Confirm new password", text: $confirm).textContentType(.newPassword)
                Toggle("Sign out my other devices", isOn: $signOutOthers)
                if let error { Text(error).foregroundStyle(.red) }
            }
            .navigationTitle("Change password")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", role: .cancel) { dismiss() }.disabled(busy) }
                ToolbarItem(placement: .confirmationAction) {
                    if busy { ProgressView() } else {
                        Button("Change") {
                            let (o, n, out) = (old, new, signOutOthers)
                            busy = true; error = nil
                            Task {
                                do { try await library.runNetwork { try $0.serverChangePassword(old: o, new: n, signOutOthers: out) }; dismiss() }
                                catch { self.error = describe(error) }
                                busy = false
                            }
                        }
                        .disabled(old.isEmpty || new.unicodeScalars.count < 12 || new != confirm)
                    }
                }
            }
        }
        .interactiveDismissDisabled(busy)
    }
}

private struct ForgotPasswordSheet: View {
    let library: Library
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
        NavigationStack {
            Form {
                Section {
                    TextField("Recovery key", text: $recoveryKey).textInputAutocapitalization(.never).autocorrectionDisabled()
                    SecureField("New password (at least 12 characters)", text: $new).textContentType(.newPassword)
                    SecureField("Confirm new password", text: $confirm).textContentType(.newPassword)
                } header: {
                    Text("Set a new password for \(user) with your recovery key.").textCase(nil)
                }
                Section {
                    TextField("Admin code (optional)", text: $code).textInputAutocapitalization(.never).autocorrectionDisabled()
                } footer: {
                    Text("An iPhone that isn’t signed in needs a code from the server’s admin.")
                }
                if let error { Text(error).foregroundStyle(.red) }
            }
            .navigationTitle("Forgot password")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", role: .cancel) { dismiss() }.disabled(busy) }
                ToolbarItem(placement: .confirmationAction) {
                    if busy { ProgressView() } else {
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
                        .disabled(recoveryKey.isEmpty || new.unicodeScalars.count < 12 || new != confirm)
                    }
                }
            }
        }
        .interactiveDismissDisabled(busy)
    }
}
