import Foundation
import Observation

/// The quick note being written: kept in UserDefaults on every change, so Esc, a crash or a
/// quit never loses it. Saving turns it into a note and clears it.
@Observable @MainActor
public final class QuickCapture {
    private struct Draft: Codable { var title = "", body = "", tags: [String] = [] }

    @ObservationIgnored private let defaults: UserDefaults
    public var title: String { didSet { persist() } }
    public var body: String { didSet { persist() } }
    public var tags: [String] { didSet { persist() } }
    public var notebookId: String? { didSet { defaults.set(notebookId, forKey: "quickNotebook") } }

    public init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        let d = defaults.data(forKey: "quickDraft").flatMap { try? JSONDecoder().decode(Draft.self, from: $0) } ?? Draft()
        title = d.title; body = d.body; tags = d.tags
        notebookId = defaults.string(forKey: "quickNotebook")
    }

    public var isEmpty: Bool {
        title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && tags.isEmpty
    }

    private func persist() {
        defaults.set(try? JSONEncoder().encode(Draft(title: title, body: body, tags: tags)), forKey: "quickDraft")
    }

    /// Creates the note and clears the draft; nil for an empty draft. On any error the draft stays.
    public func save(to library: Library) async throws -> String? {
        guard !isEmpty else { return nil }
        let book = notebookId.flatMap { id in flatIds(library.notebooks).contains(id) ? id : nil }
        let (t, b, tg) = (title.trimmingCharacters(in: .whitespacesAndNewlines), body, tags)
        let id = try await library.run { s -> String in
            let id = try s.createNote(notebookId: book).id
            if !t.isEmpty { _ = try s.setTitle(id: id, title: t) }
            if !b.isEmpty { _ = try s.applyEdit(id: id, edits: [TextEdit(from: 0, to: 0, insert: b)], baseVersion: nil) }
            if !tg.isEmpty { _ = try s.setTags(id: id, tags: tg) }
            return id
        }
        library.markStarted()
        await library.refresh()
        discard()
        return id
    }

    public func discard() { title = ""; body = ""; tags = [] }

    private func flatIds(_ books: [Notebook]) -> Set<String> {
        Set(books.flatMap { [$0.id] + flatIds($0.children) })
    }
}
