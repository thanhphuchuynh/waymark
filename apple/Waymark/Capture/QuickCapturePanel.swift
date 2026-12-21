import AppKit
import SwiftUI
import WaymarkKit

/// The floating Quick note window (board MacCapture). One panel and one draft for the app.
@MainActor
enum QuickCaptureWindow {
    static let capture = QuickCapture()
    private static var panel: CapturePanel?

    static func toggle() {
        if let p = panel, p.isVisible, p.isKeyWindow { hide() } else { show() }
    }

    static func show() {
        let p = panel ?? make()
        panel = p
        let screen = NSScreen.screens.first { NSMouseInRect(NSEvent.mouseLocation, $0.frame, false) } ?? NSScreen.main
        if let f = screen?.visibleFrame {
            p.setFrameOrigin(NSPoint(x: f.midX - p.frame.width / 2, y: f.midY - p.frame.height / 2 + f.height / 6))
        }
        p.makeKeyAndOrderFront(nil)
    }

    /// Esc: hides, keeping the draft.
    static func hide() { panel?.orderOut(nil) }

    private static func make() -> CapturePanel {
        let p = CapturePanel(contentRect: NSRect(x: 0, y: 0, width: 520, height: 360),
                             styleMask: [.titled, .closable, .fullSizeContentView, .nonactivatingPanel],
                             backing: .buffered, defer: false)
        p.isFloatingPanel = true
        p.level = .floating
        p.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        p.hidesOnDeactivate = false
        p.titleVisibility = .hidden
        p.titlebarAppearsTransparent = true
        p.isMovableByWindowBackground = true
        p.isReleasedWhenClosed = false
        p.contentView = NSHostingView(rootView: QuickCaptureView(capture: capture, close: hide)
            .tint(Accent.current))
        return p
    }
}

final class CapturePanel: NSPanel {
    override var canBecomeKey: Bool { true }
    override func cancelOperation(_ sender: Any?) { orderOut(nil) }

    /// Esc hides the panel wherever the focus is (the title's field editor would otherwise keep it),
    /// except while an input method is composing text.
    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown, event.keyCode == 53,
           (firstResponder as? NSTextInputClient)?.hasMarkedText() != true {
            orderOut(nil)
            return
        }
        super.sendEvent(event)
    }
}

struct QuickCaptureView: View {
    @Bindable var capture: QuickCapture
    let close: () -> Void
    @State private var error: String?
    @State private var newTag = ""
    @State private var editorId = UUID()   // a fresh editor after Save / Discard
    @FocusState private var titleFocused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Quick note").font(.headline).foregroundStyle(.secondary)
            TextField("Title", text: $capture.title)
                .font(.title3.bold()).textFieldStyle(.plain).focused($titleFocused)
            StyledEditor(noteId: "quick", initialText: capture.body, reload: nil, agentLines: [], fontSize: 13,
                         lineWidth: nil, spellcheck: true, browser: nil,
                         onText: { capture.body = $0 }, onEscape: close)
                .id(editorId)
                .frame(minHeight: 140)
                .background(.background.secondary, in: RoundedRectangle(cornerRadius: 6))
            HStack(spacing: 8) {
                Picker("Notebook", selection: $capture.notebookId) {
                    Text("Inbox").tag(String?.none)
                    ForEach(flatNotebooks(library.notebooks), id: \.0.id) { b, depth in
                        Text(String(repeating: "  ", count: depth) + b.name).tag(String?.some(b.id))
                    }
                }
                .labelsHidden().fixedSize()
                ForEach(capture.tags, id: \.self) { t in
                    Button { capture.tags.removeAll { $0 == t } } label: { Text("#\(t)  ×") }
                        .buttonStyle(.bordered).controlSize(.small).help("Remove #\(t)")
                }
                TextField("+ tag", text: $newTag)
                    .textFieldStyle(.plain).frame(width: 90)
                    .onSubmit {
                        let t = newTag.trimmingCharacters(in: .whitespaces).trimmingCharacters(in: CharacterSet(charactersIn: "#"))
                        if !t.isEmpty, !capture.tags.contains(t) { capture.tags.append(t) }
                        newTag = ""
                    }
            }
            if let error { Text(error).font(.callout).foregroundStyle(.red) }
            HStack {
                Text("Esc keeps the draft").font(.caption).foregroundStyle(.secondary)
                Spacer()
                Button("Discard") { capture.discard(); editorId = UUID(); error = nil; close() }
                    .keyboardShortcut(.delete, modifiers: .command)
                Button("Save") { save() }
                    .keyboardShortcut(.return, modifiers: .command)
                    .buttonStyle(.borderedProminent)
                    .disabled(capture.isEmpty)
            }
        }
        .padding(16)
        .onAppear { titleFocused = true }
    }

    private func save() {
        Task {
            do {
                _ = try await capture.save(to: library)
                error = nil; editorId = UUID(); close()
            } catch {
                self.error = "Couldn't save: \(describe(error)) Your draft is kept."
            }
        }
    }
}
