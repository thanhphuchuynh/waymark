import CoreSpotlight
import Foundation
import UniformTypeIdentifiers

/// "Show notes in Spotlight" (defaults key "spotlight").
public enum SpotlightMode: String, CaseIterable, Sendable { case on, titlesOnly, off }

/// What one note puts in Spotlight.
public struct SpotlightEntry: Equatable, Sendable {
    public let id: String, title: String, preview: String?, notebook: String?, tags: [String]
    public let created: Date, modified: Date
}

public protocol SpotlightIndex: AnyObject, Sendable {
    func index(_ entries: [SpotlightEntry]) async
    func delete(_ ids: [String]) async
    func deleteAll() async
}

/// The system's index. Item id = note id, so opening a result opens that note. Every copy of
/// the app has the same one, so it is only for the notes folder they share: with `--data-dir`
/// it is nil, or trying the app would replace the person's notes in Spotlight.
public final class CoreSpotlightIndex: SpotlightIndex, @unchecked Sendable {
    public init?(arguments: [String], environment: [String: String]) {
        guard resolveDataDir(arguments: arguments, environment: environment).keychain else { return nil }
    }
    private var index: CSSearchableIndex { .default() }

    public func index(_ entries: [SpotlightEntry]) async {
        let items = entries.map { e in
            let a = CSSearchableItemAttributeSet(contentType: .text)
            a.title = e.title
            a.contentDescription = e.preview
            a.keywords = e.tags
            a.containerTitle = e.notebook
            a.contentCreationDate = e.created
            a.contentModificationDate = e.modified
            return CSSearchableItem(uniqueIdentifier: e.id, domainIdentifier: "notes", attributeSet: a)
        }
        try? await index.indexSearchableItems(items)
    }
    public func delete(_ ids: [String]) async { try? await index.deleteSearchableItems(withIdentifiers: ids) }
    public func deleteAll() async { try? await index.deleteAllSearchableItems() }
}

/// Keeps Spotlight in line with the library, sending only what changed.
@MainActor
public final class SpotlightSync {
    private let library: Library
    private let index: SpotlightIndex
    private let defaults: UserDefaults
    private var indexed: [String: Int64] = [:]   // note id → updatedAt it was indexed at
    private var lastMode: SpotlightMode?
    private var running: Task<Void, Never>?

    public init(library: Library, index: SpotlightIndex, defaults: UserDefaults = .standard) {
        self.library = library; self.index = index; self.defaults = defaults
    }

    /// One sync at a time: a call waits for the one in progress, then runs with the current
    /// setting, so a sync that started before "Off" can't re-add previews after it.
    public func sync() async {
        let previous = running
        let task = Task { @MainActor in
            await previous?.value
            await self.run()
        }
        running = task
        await task.value
    }

    private func run() async {
        let mode = SpotlightMode(rawValue: defaults.string(forKey: "spotlight") ?? "") ?? .on
        if mode != lastMode {
            // First run (clears anything left from before) or a changed setting: start over.
            await index.deleteAll()
            indexed = [:]
            lastMode = mode
        }
        guard mode != .off else { return }
        // Locked notes and templates are never in Spotlight: one just made so is deleted with the trashed ones.
        let live = library.allNotes.filter { !$0.meta.trashed && !$0.meta.locked && !$0.meta.template }
        let ids = Set(live.map(\.meta.id))
        let gone = indexed.keys.filter { !ids.contains($0) }
        if !gone.isEmpty {
            await index.delete(gone)
            for id in gone { indexed[id] = nil }
        }
        let changed = live.filter { indexed[$0.meta.id] != $0.meta.updatedAt }
        guard !changed.isEmpty else { return }
        var previews: [String: String] = [:]
        if mode == .on {
            let want = changed.map(\.meta.id)
            previews = (try? await library.run { s in
                var out: [String: String] = [:]
                for id in want { if let n = try? s.note(id: id), !n.meta.locked { out[id] = String(n.body.prefix(300)) } }
                return out
            }) ?? [:]
        }
        let books = names(library.notebooks)
        await index.index(changed.map { n in
            let m = n.meta
            return SpotlightEntry(id: m.id, title: m.title.isEmpty ? "Untitled" : m.title, preview: previews[m.id],
                                  notebook: m.notebookId.flatMap { books[$0] }, tags: m.tags,
                                  created: Date(timeIntervalSince1970: Double(m.createdAt) / 1000),
                                  modified: Date(timeIntervalSince1970: Double(m.updatedAt) / 1000))
        })
        for n in changed { indexed[n.meta.id] = n.meta.updatedAt }
    }

    private func names(_ books: [Notebook]) -> [String: String] {
        books.reduce(into: [:]) { d, b in d[b.id] = b.name; d.merge(names(b.children)) { a, _ in a } }
    }
}
