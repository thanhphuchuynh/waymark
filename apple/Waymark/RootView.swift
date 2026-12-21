import CoreSpotlight
import SwiftUI
import WaymarkKit

struct RootView: View {
    @State private var browser = Browser(library: library)

    var body: some View {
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
        // Like Apple Notes and Bear: open with the most recent note selected.
        // A Spotlight result was opened.
        .onContinueUserActivity(CSSearchableItemActionType) { a in
            library.openRequest = a.userInfo?[CSSearchableItemActivityIdentifier] as? String
        }
        // The menu bar or Spotlight asked for a note.
        .onChange(of: library.openRequest, initial: true) { _, id in
            guard let id else { return }
            library.openRequest = nil
            Task {
                if !browser.visibleNotes.contains(where: { $0.meta.id == id }) { await browser.select(.allNotes) }
                await browser.selectNote(id)
            }
        }
        .onChange(of: browser.visibleNotes.first?.meta.id, initial: true) { _, first in
            if browser.selectedNoteId == nil, let first { Task { await browser.selectNote(first) } }
        }
        .sheet(isPresented: Binding(get: { library.sync?.locked == true && !dismissedUnlock },
                                    set: { if !$0 { dismissedUnlock = true } })) {
            UnlockView(folder: library.sync?.folder ?? "")
        }
    }

    @State private var dismissedUnlock = false
}

extension FocusedValues {
    @Entry var browser: Browser?
    @Entry var editor: EditorController?
}
