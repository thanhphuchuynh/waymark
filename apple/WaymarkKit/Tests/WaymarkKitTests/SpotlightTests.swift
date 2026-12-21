import Foundation
import Testing
@testable import WaymarkKit

final class FakeIndex: SpotlightIndex, @unchecked Sendable {
    var items: [String: SpotlightEntry] = [:]
    func index(_ e: [SpotlightEntry]) async { for x in e { items[x.id] = x } }
    func delete(_ ids: [String]) async { for i in ids { items[i] = nil } }
    func deleteAll() async { items = [:] }
}

@MainActor @Test func notesAreIndexedWithAPreview() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib); let idx = FakeIndex()
    await b.createNote(); await b.setTitle("Sync"); await b.edit(text: String(repeating: "x", count: 400))
    await lib.refresh()
    await SpotlightSync(library: lib, index: idx, defaults: suite()).sync()
    let e = try #require(idx.items[b.selectedNoteId!])
    #expect(e.title == "Sync" && e.preview?.count == 300)
}

@MainActor @Test func trashedNotesLeaveTheIndex() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib); let idx = FakeIndex()
    let s = SpotlightSync(library: lib, index: idx, defaults: suite())
    await b.createNote(); let id = b.selectedNoteId!; await lib.refresh(); await s.sync()
    #expect(idx.items[id] != nil)
    await b.trash(); await s.sync()
    #expect(idx.items[id] == nil)
}

@MainActor @Test func titlesOnlyDropsPreviewsAndOffEmptiesTheIndex() async throws {
    let d = suite(); let lib = await openLibrary(); let b = Browser(library: lib); let idx = FakeIndex()
    let s = SpotlightSync(library: lib, index: idx, defaults: d)
    await b.createNote(); await b.edit(text: "secret"); await lib.refresh(); await s.sync()
    #expect(idx.items.values.first?.preview == "secret")
    d.set(SpotlightMode.titlesOnly.rawValue, forKey: "spotlight"); await s.sync()
    #expect(!idx.items.isEmpty && idx.items.values.allSatisfy { $0.preview == nil })
    d.set(SpotlightMode.off.rawValue, forKey: "spotlight"); await s.sync()
    #expect(idx.items.isEmpty)
}

/// An index that is slow to accept items, so a second sync can start while the first is mid-way.
final class SlowIndex: SpotlightIndex, @unchecked Sendable {
    var items: [String: SpotlightEntry] = [:]
    func index(_ e: [SpotlightEntry]) async {
        try? await Task.sleep(for: .milliseconds(200))
        for x in e { items[x.id] = x }
    }
    func delete(_ ids: [String]) async { for i in ids { items[i] = nil } }
    func deleteAll() async { items = [:] }
}

@MainActor @Test func turningSpotlightOffDuringASyncLeavesNothing() async throws {
    let d = suite(); let lib = await openLibrary(); let b = Browser(library: lib); let idx = SlowIndex()
    let s = SpotlightSync(library: lib, index: idx, defaults: d)
    await b.createNote(); await b.edit(text: "secret"); await lib.refresh()
    let first = Task { await s.sync() }
    try await Task.sleep(for: .milliseconds(50))
    d.set(SpotlightMode.off.rawValue, forKey: "spotlight")
    await s.sync()
    await first.value
    #expect(idx.items.isEmpty)
}
