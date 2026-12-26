import AppKit
import SwiftUI
import WaymarkKit

private let minLockPassword = 8
private let shortPassword = "Use a lock password of at least 8 characters"

/// The first Lock Note: the password, then the recovery step (sync set up only), then the new
/// lock recovery key if one was made. `done(true)` once the lock is set up.
struct SetLockPasswordSheet: View {
    let done: (Bool) -> Void
    private enum Step { case password, recovery, newKey(String) }
    @State private var step = Step.password
    @State private var password = ""
    @State private var verify = ""
    @State private var hint = ""
    @State private var touchID = library.biometrics.available
    @State private var vaultKey = ""
    @State private var problem: String?
    @State private var checking = true
    @State private var busy = false
    @State private var error: String?
    /// Esc would throw the new key away, or look like a cancel while the lock is made all the same.
    /// Not always: the recovery step has no Cancel.
    private var holds: Bool { if case .newKey = step { true } else { busy } }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            switch step {
            case .password: passwordStep
            case .recovery: recoveryStep
            case .newKey(let key): newKeyStep(key)
            }
        }
        .textFieldStyle(.roundedBorder).padding(20).frame(width: 420)
        .interactiveDismissDisabled(holds)
        .task { problem = await library.lockSetUpProblem(); checking = false }
    }

    @ViewBuilder private var passwordStep: some View {
        Text("Set Lock Password").font(.title3.weight(.semibold))
        SecureField("Password", text: $password)
        SecureField("Verify", text: $verify)
        TextField("Hint (optional)", text: $hint)
        Toggle("Use Touch ID", isOn: $touchID).disabled(!library.biometrics.available)
        Text("Waymark can't open locked notes without the lock password or the recovery key.")
            .font(.callout).fixedSize(horizontal: false, vertical: true)
        Text("Copies made before locking stay in the sync files of devices that haven't synced since, and images already uploaded stay encrypted with your sync key, not your lock password.")
            .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        if checking { ProgressView().controlSize(.small) }
        if let problem { Text(problem).foregroundStyle(.orange).fixedSize(horizontal: false, vertical: true) }
        if let error { Text(error).foregroundStyle(.red) }
        HStack {
            Spacer()
            Button("Cancel", role: .cancel) { done(false) }.keyboardShortcut(.cancelAction).disabled(busy)
            Button("Set") {
                guard password.unicodeScalars.count >= minLockPassword else { error = shortPassword; return }
                error = nil
                // Ruling 6: the vault's recovery key exists only with sync.
                if library.sync?.folder != nil || library.sync?.server != nil { step = .recovery } else { setUp(nil) }
            }
            .keyboardShortcut(.defaultAction)
            .disabled(checking || problem != nil || busy || password.isEmpty || password != verify)
        }
    }

    @ViewBuilder private var recoveryStep: some View {
        Text("Set Lock Password").font(.title3.weight(.semibold))
        Text("Enter your recovery key so it can also open locked notes").fixedSize(horizontal: false, vertical: true)
        TextField("Recovery key", text: $vaultKey).font(.system(.body, design: .monospaced))
        if let error { Text(error).foregroundStyle(.red) }
        HStack {
            if busy { ProgressView().controlSize(.small) }
            Spacer()
            Button("I don't have it") { setUp(nil) }.disabled(busy)
            Button("Use Recovery Key") { setUp(vaultKey.trimmingCharacters(in: .whitespacesAndNewlines)) }
                .keyboardShortcut(.defaultAction).disabled(busy || vaultKey.isEmpty)
        }
    }

    @ViewBuilder private func newKeyStep(_ key: String) -> some View {
        Text("Your lock recovery key").font(.title3.weight(.semibold))
        HStack {
            Text(key).font(.system(.body, design: .monospaced)).textSelection(.enabled)
            Spacer()
            Button("Copy") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(key, forType: .string)
            }
        }
        .padding(10).background(.quaternary, in: RoundedRectangle(cornerRadius: 6))
        Text("Save it somewhere safe. It is shown only once.").foregroundStyle(.secondary)
        // No Return: a second one, meant for the step before, would take the key away unread.
        HStack { Spacer(); Button("Done") { done(true) } }
    }

    private func setUp(_ vaultRecoveryKey: String?) {
        let (p, h, on) = (password, hint.trimmingCharacters(in: .whitespaces), touchID)
        busy = true; error = nil
        Task {
            do {
                let key = try await library.setUpLock(password: p, hint: h.isEmpty ? nil : h, vaultRecoveryKey: vaultRecoveryKey)
                await library.setTouchID(on)   // after: it saves the new key for Touch ID
                if let key { step = .newKey(key) } else { done(true) }
            } catch { self.error = describe(error) }
            busy = false
        }
    }
}

/// The lock password (or the lock recovery key) for locked notes. `done(true)` once unlocked.
struct UnlockSheet: View {
    let done: (Bool) -> Void
    @State private var secret = ""
    @State private var useRecovery = false
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        let hints = library.lock.keys.filter { !$0.unlocked }.compactMap(\.hint)
        VStack(alignment: .leading, spacing: 10) {
            Text("Enter Lock Password").font(.title3.weight(.semibold))
            if useRecovery {
                TextField("Recovery key", text: $secret).font(.system(.body, design: .monospaced))
            } else {
                SecureField("Password", text: $secret)
                ForEach(hints, id: \.self) { Text("Hint: \($0)").font(.caption).foregroundStyle(.secondary) }
            }
            if let error { Text(error).foregroundStyle(.red) }
            HStack {
                Button(useRecovery ? "Use Password" : "Use Recovery Key") { useRecovery.toggle(); secret = ""; error = nil }
                    .buttonStyle(.link)
                if busy { ProgressView().controlSize(.small) }
                Spacer()
                Button("Cancel", role: .cancel) { done(false) }.keyboardShortcut(.cancelAction)
                Button("Unlock") {
                    let (s, recovery) = (secret, useRecovery)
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
                .keyboardShortcut(.defaultAction).disabled(busy || secret.isEmpty)
            }
        }
        .textFieldStyle(.roundedBorder).padding(20).frame(width: 380)
    }
}

/// Settings › General › Locked Notes › Change Password…: the key and Touch ID stay the same.
struct ChangeLockPasswordSheet: View {
    @Environment(\.dismiss) private var dismiss
    @State private var old = ""
    @State private var new = ""
    @State private var verify = ""
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Change Lock Password").font(.title3.weight(.semibold))
            SecureField("Current password", text: $old)
            SecureField("New password", text: $new)
            SecureField("Verify", text: $verify)
            if let error { Text(error).foregroundStyle(.red) }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction).disabled(busy)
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
                .keyboardShortcut(.defaultAction).disabled(busy || old.isEmpty || new.isEmpty || new != verify)
            }
        }
        .textFieldStyle(.roundedBorder).padding(20).frame(width: 380)
        .interactiveDismissDisabled(busy)   // the password changes all the same
    }
}
