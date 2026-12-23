import Foundation
import Testing
@testable import WaymarkKit

@MainActor @Test func pastedImageBecomesAReferenceAndReadsBack() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.createNote()
    // A 1×1 PNG.
    let png = try #require(Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhWpRNQAAAABJRU5ErkJggg=="))
    let ref = try await b.addImage(png)
    #expect(ref.hasPrefix("![](wm-img://") && ref.hasSuffix(")"))
    let hash = String(ref.dropFirst("![](wm-img://".count).dropLast())
    #expect(await lib.image(hash) == png)
}

@MainActor @Test func wikiLinkOpensTheNoteByTitle() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.createNote(); let first = try #require(b.selectedNoteId)
    await b.setTitle("Sync protocol")
    await b.createNote()
    #expect(await b.openNote(titled: "sync PROTOCOL"))
    #expect(b.selectedNoteId == first)
    #expect(await b.openNote(titled: "nope") == false)
    #expect(lib.noteTitles.contains("Sync protocol"))
}

@Test func fittedImageSizeKeepsAspectAndCaps() {
    #expect(fittedImageSize(CGSize(width: 1000, height: 500), width: 300) == CGSize(width: 300, height: 150))
    #expect(fittedImageSize(CGSize(width: 100, height: 1000), width: 300) == CGSize(width: 48, height: 480))
    #expect(fittedImageSize(CGSize(width: 0, height: 10), width: 300) == .zero)
}

@Test func defaultVaultFolderForThisPlatform() {
    #if os(iOS)
    #expect(defaultDataDir().hasSuffix("/Library/Application Support/Waymark/vault"))
    #else
    #expect(defaultDataDir().hasSuffix("/Library/Application Support/app.waymark.desktop/vault"))
    #endif
}

@MainActor @Test func opensWithSessionOptions() async {
    let lib = Library(defaults: UserDefaults(suiteName: "waymark-test-\(UUID().uuidString)")!)
    await lib.open(dataDir: tempVault(), keychain: false,
                   options: SessionOptions(agentEndpoint: false, autoSync: false, deviceName: "Test phone"))
    #expect(lib.phase == .firstLaunch)
}
