import SwiftUI
import WaymarkKit

/// A centred message with a symbol, a title, a line of text and actions.
struct StateMessage<Actions: View>: View {
    let symbol: String
    let title: String
    let message: String
    @ViewBuilder var actions: Actions

    var body: some View {
        VStack(spacing: 12) {
            Image(systemName: symbol).font(.system(size: 34, weight: .light)).foregroundStyle(.secondary)
            Text(title).font(.title2.weight(.semibold))
            Text(message).foregroundStyle(.secondary).multilineTextAlignment(.center).frame(maxWidth: 380)
            actions.padding(.top, 4)
        }
        .padding(32)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

struct FirstLaunchView: View {
    let browser: Browser
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        StateMessage(symbol: "square.stack.3d.up", title: "Welcome to Waymark",
                     message: "Notes stay on this Mac. Turn on sync later to share them, encrypted, through a folder you already use.") {
            VStack(spacing: 8) {
                Button("Start writing") {
                    Task { library.markStarted(); await browser.createNote() }
                }
                .buttonStyle(.borderedProminent).controlSize(.large).keyboardShortcut(.defaultAction)
                Button("Join a synced vault…") { openSettings() }.buttonStyle(.link)
            }
        }
    }
}

struct VaultInUseView: View {
    @State private var retrying = false
    var body: some View {
        StateMessage(symbol: "lock.rectangle.stack", title: "Waymark is open in another app",
                     message: "Quit the other Waymark app, then try again.") {
            Button(retrying ? "Trying…" : "Retry") {
                retrying = true
                Task { await library.retryOpen(); retrying = false }
            }
            .disabled(retrying).keyboardShortcut(.defaultAction)
        }
    }
}

struct FailedView: View {
    let message: String
    var body: some View {
        StateMessage(symbol: "exclamationmark.triangle", title: "Waymark couldn’t open your notes", message: message) {
            Button("Retry") { Task { await library.retryOpen() } }.keyboardShortcut(.defaultAction)
        }
    }
}

struct EmptyNotebookView: View {
    let name: String
    let browser: Browser
    var body: some View {
        if browser.selection == .trash {
            StateMessage(symbol: "trash", title: "Trash is empty", message: "Notes you delete wait here until you empty it.") {}
        } else if let empty = browser.selection.emptyText {
            StateMessage(symbol: "doc.text", title: empty.title, message: empty.message) {
                Button("New Template") { Task { await browser.createNote() } }
            }
        } else {
            let filing = [SidebarItem.allNotes, .inbox].contains(browser.selection) || { if case .notebook = browser.selection { true } else { false } }()
            StateMessage(symbol: "doc.text", title: "No notes in \(name)",
                         message: filing ? "Or drop .md files here. In a note, type [[ to link another note." : "") {
                Button("New note ⌘N") { Task { await browser.createNote() } }
            }
        }
    }
}

struct NoResultsView: View {
    let name: String
    let browser: Browser
    var body: some View {
        StateMessage(symbol: "magnifyingglass", title: browser.noMatchTitle(in: name),
                     message: "Narrow with tag:rust · status:active · book:Work") {
            if !browser.searchAll && browser.selection != .allNotes {
                Button("Search all notebooks") { Task { await browser.searchEverywhere() } }
            }
        }
    }
}

/// Asks for the passphrase (or the recovery key) of a synced vault.
struct UnlockView: View {
    let folder: String
    var onDone: () -> Void = {}
    @Environment(\.dismiss) private var dismiss
    @State private var secret = ""
    @State private var useRecovery = false
    @State private var error: String?
    @State private var busy = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Unlock “\(URL(filePath: folder).lastPathComponent)”").font(.title3.weight(.semibold))
            Text(useRecovery ? "Enter the recovery key you saved when you set up sync."
                             : "Enter the passphrase you set on your other Mac.")
                .foregroundStyle(.secondary)
            SecureField(useRecovery ? "Recovery key" : "Passphrase", text: $secret)
                .textFieldStyle(.roundedBorder).onSubmit(unlock)
            if let error { Text(error).font(.callout).foregroundStyle(.red) }
            Button(useRecovery ? "Use passphrase instead" : "Use recovery key instead") {
                useRecovery.toggle(); error = nil
            }
            .buttonStyle(.link)
            if library.usesKeychain {
                Text("Waymark remembers it in your Keychain on this Mac.").font(.caption).foregroundStyle(.secondary)
            }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Unlock", action: unlock).keyboardShortcut(.defaultAction).disabled(secret.isEmpty || busy)
            }
        }
        .padding(20).frame(width: 400)
    }

    private func unlock() {
        guard !secret.isEmpty else { return }
        busy = true
        let (folder, secret) = (folder, secret)
        Task {
            do {
                try await library.run { try $0.syncUnlock(folder: folder, secret: secret) }
                library.markStarted()
                await library.refresh()
                Task { await library.syncNow() }
                onDone()
                dismiss()
            } catch {
                self.error = "That passphrase didn’t unlock this vault. Check caps lock, or use the recovery key."
            }
            busy = false
        }
    }
}

/// Shown after sync is set up, until the person says they saved it.
struct RecoveryKeySheet: View {
    let key: RecoveryKey

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Save your recovery key").font(.title3.weight(.semibold))
            if let account = key.account { Text(account).foregroundStyle(.secondary) }
            HStack {
                Text(key.key).font(.system(.body, design: .monospaced)).textSelection(.enabled)
                Spacer()
                Button("Copy") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(key.key, forType: .string)
                }
            }
            .padding(10).background(.quaternary, in: RoundedRectangle(cornerRadius: 6))
            Text(key.account == nil
                ? "If you forget your passphrase, this key is the only way back into your synced notes. Waymark can’t recover it for you."
                : "Save this recovery key. Waymark can't show it again.")
                .foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            // No Return: this comes to the front by itself, and a Return typed for a note would delete the key.
            HStack { Spacer(); Button("I’ve saved it") { library.recoveryKeySaved() } }
        }
        .padding(20).frame(width: 440)
    }
}
