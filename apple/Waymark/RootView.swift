import SwiftUI
import WaymarkKit

struct RootView: View {
    @State private var browser = Browser(library: library)
    @Environment(\.openSettings) private var openSettings
    @AppStorage("settingsTab") private var settingsTab = SettingsTab.general.rawValue

    var body: some View {
        Group {
            switch library.phase {
            case .opening:
                ProgressView("Opening your notes…").frame(maxWidth: .infinity, maxHeight: .infinity)
            case .firstLaunch:
                FirstLaunchView(browser: browser)
            case .vaultInUse:
                VaultInUseView()
            case .failed(let message):
                FailedView(message: message)
            case .ready:
                MainView(browser: browser)
            }
        }
        // Settings › Sync shows it: also at a start after Waymark ended before it was saved.
        .onChange(of: library.pendingRecoveryKey, initial: true) { _, key in
            guard key != nil else { return }
            settingsTab = SettingsTab.sync.rawValue
            openSettings()
        }
    }
}

struct MainView: View {
    @Bindable var browser: Browser

    var body: some View {
        NavigationSplitView {
            SidebarView(browser: browser)
                .navigationSplitViewColumnWidth(min: 200, ideal: 240, max: 360)
        } content: {
            NoteListView(browser: browser)
                .navigationSplitViewColumnWidth(min: 260, ideal: 320, max: 480)
        } detail: {
            NoteDetailView(browser: browser)
        }
        .focusedSceneValue(\.browser, browser)
        .onAppear {
            browser.backlinksOpen = backlinksOpen
            // Only as a window appears: the new tab takes the note, not a window already open.
            guard let id = library.tabRequest else { return }
            library.tabRequest = nil
            opening = id
            Task {
                await browser.selectNote(id)
                opening = nil
            }
        }
        .onChange(of: browser.backlinksOpen) { _, open in backlinksOpen = open }
        // Like Apple Notes and Bear: open with the most recent note selected.
        // The menu bar or Spotlight asked for a note. Claimed at once so only one window opens it;
        // `opening` keeps the most-recent-note default below from racing it.
        .onChange(of: library.openRequest, initial: true) { _, id in
            guard let id else { return }
            library.openRequest = nil
            opening = id
            Task {
                await browser.show(id)
                opening = nil
            }
        }
        .onChange(of: browser.visibleNotes.first?.meta.id, initial: true) { _, first in
            if browser.selectedNoteId == nil, opening == nil, library.openRequest == nil, library.tabRequest == nil, let first {
                Task { await browser.selectNote(first) }
            }
        }
        // The missed-reminders notification was opened.
        .onChange(of: library.openReminders, initial: true) { _, open in
            guard open else { return }
            library.openReminders = false
            Task { await browser.select(.reminders) }
        }
        .sheet(isPresented: $browser.showingImport) { ImportWindow(browser: browser) }
        .sheet(item: $browser.metaSheet) { MetaSheetView(sheet: $0) }
        .sheet(isPresented: Binding(get: { library.sync?.folder != nil && library.sync?.locked == true && !dismissedUnlock },
                                    set: { if !$0 { dismissedUnlock = true } })) {
            UnlockView(folder: library.sync?.folder ?? "")
        }
    }

    @State private var dismissedUnlock = false
    @State private var opening: String?
    @SceneStorage("backlinksOpen") private var backlinksOpen = true
}

extension FocusedValues {
    @Entry var browser: Browser?
    @Entry var editor: EditorController?
}
