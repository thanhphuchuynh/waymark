import SwiftUI
import UniformTypeIdentifiers
import WaymarkKit

private let minLockPassword = 8
private let shortPassword = "Use a lock password of at least 8 characters"

/// The first Lock Note: the password, then the recovery step (sync set up only), then the new
/// lock recovery key if one was made. `done(true)` once the lock is set up.
struct SetLockPasswordSheet: View {
    let library: Library
    let done: (Bool) -> Void
    private enum Step { case password, recovery, newKey(String) }
    @State private var step = Step.password
    @State private var password = ""
    @State private var verify = ""
    @State private var hint = ""
    @State private var faceID: Bool
    @State private var vaultKey = ""
    @State private var problem: String?
    @State private var checking = true
    @State private var busy = false
    @State private var error: String?

    init(library: Library, done: @escaping (Bool) -> Void) {
        (self.library, self.done) = (library, done)
        _faceID = State(initialValue: library.biometrics.available)
    }

    var body: some View {
        NavigationStack {
            Form {
                switch step {
                case .password: passwordStep
                case .recovery: recoveryStep
                case .newKey(let key): newKeyStep(key)
                }
            }
            .navigationTitle("Set Lock Password")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { toolbar }
        }
        .interactiveDismissDisabled()
        .modifier(PrivacyCover(library: library))   // a sheet is above the window's cover: the new key
        .task { problem = await library.lockSetUpProblem(); checking = false }
    }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        switch step {
        case .password:
            ToolbarItem(placement: .cancellationAction) { Button("Cancel") { done(false) }.disabled(busy) }
            ToolbarItem(placement: .confirmationAction) {
                Button("Set") {
                    guard password.unicodeScalars.count >= minLockPassword else { error = shortPassword; return }
                    error = nil
                    // Ruling 6: the vault's recovery key exists only with sync.
                    if library.sync?.folder != nil || library.sync?.server != nil { step = .recovery } else { setUp(nil) }
                }
                .disabled(checking || problem != nil || busy || password.isEmpty || password != verify)
            }
        case .recovery:
            ToolbarItem(placement: .cancellationAction) { Button("Cancel") { done(false) }.disabled(busy) }
        case .newKey:
            ToolbarItem(placement: .confirmationAction) { Button("Done") { done(true) } }
        }
    }

    @ViewBuilder private var passwordStep: some View {
        Section {
            SecureField("Password", text: $password)
            SecureField("Verify", text: $verify)
            TextField("Hint (optional)", text: $hint)
            Toggle("Use Face ID", isOn: $faceID).disabled(!library.biometrics.available)
        } footer: {
            VStack(alignment: .leading, spacing: 8) {
                Text("Waymark can't open locked notes without the lock password or the recovery key.").foregroundStyle(.primary)
                Text("Copies made before locking stay in the sync files of devices that haven't synced since, and images already uploaded stay encrypted with your sync key, not your lock password.")
                if checking || busy { ProgressView() }
                if let problem { Text(problem).foregroundStyle(.orange) }
                if let error { Text(error).foregroundStyle(.red) }
            }
        }
    }

    @ViewBuilder private var recoveryStep: some View {
        Section {
            TextField("Recovery key", text: $vaultKey)
                .font(.body.monospaced()).textInputAutocapitalization(.characters).autocorrectionDisabled()
        } header: {
            Text("Enter your recovery key so it can also open locked notes").textCase(nil)
        } footer: {
            if let error { Text(error).foregroundStyle(.red) }
        }
        Section {
            Button("Use Recovery Key") { setUp(vaultKey.trimmingCharacters(in: .whitespacesAndNewlines)) }
                .disabled(busy || vaultKey.isEmpty)
            Button("I don't have it") { setUp(nil) }.disabled(busy)
        }
    }

    @ViewBuilder private func newKeyStep(_ key: String) -> some View {
        Section {
            Text(key).font(.body.monospaced()).textSelection(.enabled)
            Button("Copy") { copyLocally(key) }
        } header: {
            Text("Your lock recovery key").textCase(nil)
        } footer: {
            Text("Save it somewhere safe. It is shown only once.")
        }
    }

    private func setUp(_ vaultRecoveryKey: String?) {
        let (p, h, on) = (password, hint.trimmingCharacters(in: .whitespaces), faceID)
        busy = true; error = nil
        Task {
            do {
                let key = try await library.setUpLock(password: p, hint: h.isEmpty ? nil : h, vaultRecoveryKey: vaultRecoveryKey)
                await library.setTouchID(on)   // after: it saves the new key for Face ID
                if let key { step = .newKey(key) } else { done(true) }
            } catch { self.error = describe(error) }
            busy = false
        }
    }
}

/// The lock password (or the lock recovery key) for locked notes. `done(true)` once unlocked.
struct UnlockSheet: View {
    let library: Library
    let done: (Bool) -> Void
    @State private var secret = ""
    @State private var useRecovery = false
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        let hints = library.lock.keys.filter { !$0.unlocked }.compactMap(\.hint)
        NavigationStack {
            Form {
                Section {
                    if useRecovery {
                        TextField("Recovery key", text: $secret)
                            .font(.body.monospaced()).textInputAutocapitalization(.characters).autocorrectionDisabled()
                    } else {
                        SecureField("Password", text: $secret).onSubmit(unlock)
                    }
                } footer: {
                    VStack(alignment: .leading, spacing: 6) {
                        if !useRecovery { ForEach(hints, id: \.self) { Text("Hint: \($0)") } }
                        if busy { ProgressView() }
                        if let error { Text(error).foregroundStyle(.red) }
                    }
                }
                Button(useRecovery ? "Use Password" : "Use Recovery Key") { useRecovery.toggle(); secret = ""; error = nil }
            }
            .navigationTitle("Enter Lock Password")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { done(false) } }
                ToolbarItem(placement: .confirmationAction) { Button("Unlock", action: unlock).disabled(busy || secret.isEmpty) }
            }
        }
        .modifier(PrivacyCover(library: library))
    }

    private func unlock() {
        let (s, recovery) = (secret, useRecovery)
        guard !s.isEmpty, !busy else { return }
        busy = true; error = nil
        Task {
            do {
                if recovery { try await library.unlock(recoveryKey: s.trimmingCharacters(in: .whitespacesAndNewlines)) }
                else { try await library.unlock(password: s) }
                done(true)
            } catch { self.error = describe(error) }
            busy = false
        }
    }
}

/// Settings › Locked Notes › Change Password…: the key and Face ID stay the same.
struct ChangeLockPasswordSheet: View {
    let library: Library
    @Environment(\.dismiss) private var dismiss
    @State private var old = ""
    @State private var new = ""
    @State private var verify = ""
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    SecureField("Current password", text: $old)
                    SecureField("New password", text: $new)
                    SecureField("Verify", text: $verify)
                } footer: {
                    if let error { Text(error).foregroundStyle(.red) }
                }
            }
            .navigationTitle("Change Lock Password")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() }.disabled(busy) }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Change") {
                        guard new.unicodeScalars.count >= minLockPassword else { error = shortPassword; return }
                        let (o, n) = (old, new)
                        busy = true; error = nil
                        Task {
                            do { try await library.changeLockPassword(old: o, new: n); dismiss() }
                            catch { self.error = describe(error) }
                            busy = false
                        }
                    }
                    .disabled(busy || old.isEmpty || new.isEmpty || new != verify)
                }
            }
        }
        .interactiveDismissDisabled(busy)   // the password changes all the same
        .modifier(PrivacyCover(library: library))
    }
}

/// In place of a locked note's editor while no held key opens it.
struct LockedNoteView: View {
    let note: NoteMeta?
    let browser: Browser

    var body: some View {
        let library = browser.library
        VStack(spacing: 12) {
            Image(systemName: "lock.fill").font(.system(size: 40)).foregroundStyle(.secondary)
            Text(note.map { $0.title.isEmpty ? "Untitled" : $0.title } ?? "Untitled").font(.title2.weight(.semibold))
            Text("This note is locked").foregroundStyle(.secondary)
            if library.useTouchID && library.biometrics.available {
                Button("Use Face ID") { Task { _ = await library.unlockWithBiometrics() } }
                    .buttonStyle(.borderedProminent)
            }
            Button("Use Lock Password…") { browser.lockSheet = .unlock }
        }
        .padding()
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// Settings › Locked Notes (ruling 21).
struct LockedNotesSettings: View {
    let library: Library
    @State private var changing = false
    @State private var unlocking = false
    @State private var merging = false
    @State private var error: String?

    var body: some View {
        let lock = library.lock
        Form {
            Section {
                Toggle("Use Face ID", isOn: Binding(get: { library.useTouchID }, set: { on in Task { await library.setTouchID(on) } }))
                    .disabled(!library.biometrics.available)
            }
            if lock.setUp {
                Section {
                    Button("Change Password…") { changing = true }
                    Button("Lock Now") { Task { await library.lockNow() } }.disabled(!lock.unlocked)
                }
                if lock.keys.count == 2 {
                    Section {
                        // Both keys must be held: the other password first if not.
                        Button("Merge") { if lock.keys.allSatisfy(\.unlocked) { merging = true } else { unlocking = true } }
                    } header: {
                        Text("Two lock passwords are in use").textCase(nil)
                    }
                }
            } else {
                Text("Lock a note from its More menu to set a lock password.").foregroundStyle(.secondary)
            }
            if let error { Text(error).foregroundStyle(.red) }
        }
        .navigationTitle("Locked Notes")
        .sheet(isPresented: $changing) { ChangeLockPasswordSheet(library: library) }
        .sheet(isPresented: $unlocking) {
            UnlockSheet(library: library) { ok in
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

/// A locked note's text stays on this iPhone (no Universal Clipboard); other text as usual.
func copyToPasteboard(_ s: String, locked: Bool) {
    if locked { copyLocally(s) } else { UIPasteboard.general.string = s }
}

/// This iPhone only, not Universal Clipboard, and gone after 2 minutes.
func copyLocally(_ s: String) {
    UIPasteboard.general.setItems([[UTType.plainText.identifier: s]],
                                  options: [.localOnly: true, .expirationDate: Date.now.addingTimeInterval(120)])
}

/// Covers the window in the same pass as the scene leaving `.active` while a lock key is held,
/// so the app switcher's snapshot (saved to disk) never shows a locked note. `lockNow` follows
/// on `.background`, asynchronously.
struct PrivacyCover: ViewModifier {
    let library: Library
    @Environment(\.scenePhase) private var scenePhase

    func body(content: Content) -> some View {
        content.overlay {
            if scenePhase != .active, library.lock.unlocked {
                Rectangle().fill(.background).ignoresSafeArea()
                    .overlay { Image(systemName: "lock.fill").font(.system(size: 40)).foregroundStyle(.secondary) }
                    .accessibilityElement()
                    .accessibilityLabel("Locked notes are hidden")
                    .accessibilityIdentifier("privacy-cover")
            }
        }
    }
}
