import SwiftUI

/// The bar under a note's title after a rename; nothing without one.
public struct RenameBarView: View {
    let browser: Browser
    @Environment(\.colorScheme) private var scheme
    public init(browser: Browser) { self.browser = browser }

    public var body: some View {
        if let bar = browser.shownBar, let line = browser.renameText {
            Group {
                if case .done = bar.phase {
                    HStack(spacing: 8) {
                        text(line)
                        button("Undo") { Task { await browser.undoLinks(bar) } }.buttonStyle(.bordered).fixedSize()
                    }
                } else {
                    question(line, bar).disabled(bar.phase.isUpdating)
                }
            }
            .font(.callout)
            .padding(.leading, 12).padding(.trailing, 10).padding(.vertical, 8)
            .background(blue, in: RoundedRectangle(cornerRadius: 9))
            .accessibilityElement(children: .contain)
            .onChange(of: line, initial: true) { _, line in AccessibilityNotification.Announcement(line).post() }
        }
    }

    @ViewBuilder private func question(_ line: String, _ bar: RenameBar) -> some View {
        #if os(iOS)
        VStack(alignment: .leading, spacing: 8) {
            text(line)
            HStack(spacing: 8) { answers(bar) }
        }
        #else
        HStack(spacing: 8) {
            text(line)
            answers(bar).fixedSize()
        }
        #endif
    }

    @ViewBuilder private func answers(_ bar: RenameBar) -> some View {
        button("Update Links", wide: true) { Task { await browser.updateLinks(bar) } }.buttonStyle(.borderedProminent)
        button("Not Now", wide: true) { browser.dismissRename(bar) }.buttonStyle(.bordered)
    }

    /// Every line of it: the note's text below takes only the height that is left. Verbatim, as
    /// a title can look like Markdown.
    private func text(_ line: String) -> some View {
        Text(verbatim: line).fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// On iOS a finger's target, and `wide` ones share the width.
    private func button(_ title: String, wide: Bool = false, _ action: @escaping () -> Void) -> some View {
        #if os(iOS)
        Button(action: action) { Text(title).frame(maxWidth: wide ? .infinity : nil) }
            .controlSize(.large).frame(minHeight: 44)
        #else
        Button(title, action: action)
        #endif
    }

    private var blue: Color {
        scheme == .dark ? Color(red: 0x4a / 255, green: 0x9d / 255, blue: 1, opacity: 0x2b / 255)
            : Color(red: 0x0a / 255, green: 0x63 / 255, blue: 0xd6 / 255, opacity: 0x1a / 255)
    }
}

private extension RenameBar.Phase {
    var isUpdating: Bool { if case .updating = self { true } else { false } }
}

/// Settings › Editor: what happens to the links to a note you rename. The setting is the vault's.
public struct OnRenamePicker: View {
    let library: Library
    public init(library: Library) { self.library = library }

    public var body: some View {
        Picker("When renaming a note", selection: Binding(
            get: { library.onRename },
            set: { on in Task { await library.setOnRename(on) } })) {
            Text("Ask").tag(OnRename.ask)
            Text("Always update").tag(OnRename.always)
            Text("Never").tag(OnRename.never)
        }
        Text(verbatim: "Changes [[links]] to it in your other notes. Locked notes stay as they are.")
            .font(.caption).foregroundStyle(.secondary)
    }
}
