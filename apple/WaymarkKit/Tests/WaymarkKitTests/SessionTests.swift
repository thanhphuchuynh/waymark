import Foundation
import Testing
@testable import WaymarkKit

final class NullListener: SessionListener {
    func noteChanged(id: String, source: ChangeSource) {}
    func notesChanged() {}
    func syncStatusChanged(status: SyncState) {}
}

func tempVault() -> URL {
    FileManager.default.temporaryDirectory.appending(path: "waymark-test-\(UUID().uuidString)")
}

@Test func createAndReadBack() async throws {
    let store = try VaultStore(dataDir: tempVault(), keychain: false, listener: NullListener())
    let text = try await store.run { s in
        let n = try s.createNote(notebookId: nil)
        _ = try s.applyEdit(id: n.id, edits: [TextEdit(from: 0, to: 0, insert: "Hello")], baseVersion: nil)
        return try s.note(id: n.id).body
    }
    #expect(text == "Hello")
}

@Test func editAfterEmojiLandsInPlace() async throws {
    let store = try VaultStore(dataDir: tempVault(), keychain: false, listener: NullListener())
    let text = try await store.run { s in
        let id = try s.createNote(notebookId: nil).id
        _ = try s.applyEdit(id: id, edits: [TextEdit(from: 0, to: 0, insert: "👋x")], baseVersion: nil)
        // NSString (UTF-16) range of "x", as NSTextView reports it.
        let r = ("👋x" as NSString).range(of: "x")
        let edit = TextEdit(from: UInt32(r.location), to: UInt32(r.location + r.length), insert: "y")
        _ = try s.applyEdit(id: id, edits: [edit], baseVersion: nil)
        return try s.note(id: id).body
    }
    #expect(text == "👋y")
}

@Test func secondStoreOnSameFolderIsVaultInUse() async throws {
    let dir = tempVault()
    let first = try VaultStore(dataDir: dir, keychain: false, listener: NullListener())
    #expect(throws: WaymarkError.VaultInUse) {
        _ = try VaultStore(dataDir: dir, keychain: false, listener: NullListener())
    }
    _ = first
}
