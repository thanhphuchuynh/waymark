import AppKit
import Foundation
import Testing
@testable import WaymarkKit

@MainActor @Test func pastedImageBecomesAReferenceAndReadsBack() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.createNote()
    let img = NSImage(size: NSSize(width: 2, height: 2), flipped: false) { r in NSColor.red.setFill(); r.fill(); return true }
    let png = try #require(img.tiffRepresentation.flatMap { NSBitmapImageRep(data: $0)?.representation(using: .png, properties: [:]) })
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
