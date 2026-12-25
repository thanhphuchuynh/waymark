import AppKit
import SwiftUI
import WaymarkKit

extension Color {
    init(hex: UInt32) {
        self.init(red: Double(hex >> 16 & 0xff) / 255, green: Double(hex >> 8 & 0xff) / 255, blue: Double(hex & 0xff) / 255)
    }

    /// One colour in light mode, another in dark.
    init(light: UInt32, dark: UInt32) {
        self.init(nsColor: NSColor(name: nil) { appearance in
            let isDark = appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
            let h = isDark ? dark : light
            return NSColor(srgbRed: CGFloat(h >> 16 & 0xff) / 255, green: CGFloat(h >> 8 & 0xff) / 255,
                           blue: CGFloat(h & 0xff) / 255, alpha: 1)
        })
    }
}

enum Accent: String, CaseIterable, Identifiable {
    case amber, teal, blue, coral
    var id: String { rawValue }
    var color: Color {
        switch self {
        case .amber: Color(hex: 0xF2A93B)
        case .teal: Color(hex: 0x5FC4A6)
        case .blue: Color(hex: 0x7AA7FF)
        case .coral: Color(hex: 0xE07A5F)
        }
    }
    static var current: Color {
        Accent(rawValue: UserDefaults.standard.string(forKey: "accent") ?? "")?.color ?? Accent.amber.color
    }
}

extension NoteStatus: @retroactive Identifiable, @retroactive CaseIterable {
    public var id: Self { self }
    public static var allCases: [NoteStatus] { [.active, .onHold, .completed, .dropped] }

    var label: String {
        switch self {
        case .active: "Active"
        case .onHold: "On hold"
        case .completed: "Completed"
        case .dropped: "Dropped"
        }
    }
    var color: Color {
        switch self {
        case .active: Color(light: 0x2f7fd0, dark: 0x5aa9f0)
        case .onHold: Color(hex: 0xa77fd8)
        case .completed: Color(hex: 0x34a77d)
        case .dropped: .secondary
        }
    }
    var icon: String {
        switch self {
        case .active: "circle.dotted.circle"
        case .onHold: "pause.circle"
        case .completed: "checkmark.circle"
        case .dropped: "xmark.circle"
        }
    }
}

extension Notebook: @retroactive Identifiable {
    var childList: [Notebook]? { children.isEmpty ? nil : children }
}

/// Notebook name by id, searching the whole tree.
func notebookName(_ id: String?, in books: [Notebook]) -> String? {
    guard let id else { return nil }
    for b in books {
        if b.id == id { return b.name }
        if let n = notebookName(id, in: b.children) { return n }
    }
    return nil
}

/// Every notebook with its depth, for menus.
func flatNotebooks(_ books: [Notebook], depth: Int = 0) -> [(Notebook, Int)] {
    books.flatMap { [($0, depth)] + flatNotebooks($0.children, depth: depth + 1) }
}

@MainActor extension SidebarItem {
    func title(in library: Library) -> String {
        switch self {
        case .allNotes: "All Notes"
        case .inbox: "Inbox"
        case .agents: "Edited by agents"
        case .reminders: "Reminders"
        case .notebook(let id): notebookName(id, in: library.notebooks) ?? "Notebook"
        case .status(let s): s.label
        case .tag(let t): "#\(t)"
        case .templates: "Templates"
        case .trash: "Trash"
        }
    }
}

/// The amber "an agent changed this" mark.
struct AgentMark: View {
    var label = false
    var body: some View {
        HStack(spacing: 3) {
            Image(systemName: "sparkle")
            if label { Text("Agent") }
        }
        .font(.caption2.weight(.semibold))
        .foregroundStyle(Accent.current)
        .accessibilityLabel("Changed by an agent")
    }
}
