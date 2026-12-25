import CoreGraphics
import CoreText
import Foundation
import ImageIO
import Testing
@testable import WaymarkKit

/// Black `text` on white, drawn here so no test needs a picture on disk.
private func drawn(_ text: String) throws -> CGImage {
    let c = try #require(CGContext(data: nil, width: 900, height: 300, bitsPerComponent: 8, bytesPerRow: 0,
                                   space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
    c.setFillColor(CGColor(red: 1, green: 1, blue: 1, alpha: 1))
    c.fill(CGRect(x: 0, y: 0, width: 900, height: 300))
    let line = CTLineCreateWithAttributedString(NSAttributedString(string: text, attributes: [
        NSAttributedString.Key(kCTFontAttributeName as String): CTFontCreateWithName("Helvetica" as CFString, 80, nil),
    ]))
    c.textPosition = CGPoint(x: 60, y: 200)  // bottom-left origin: near the top
    CTLineDraw(line, c)
    return try #require(c.makeImage())
}

private func png(_ image: CGImage) throws -> Data {
    let out = NSMutableData()
    let d = try #require(CGImageDestinationCreateWithData(out, "public.png" as CFString, 1, nil))
    CGImageDestinationAddImage(d, image, nil)
    #expect(CGImageDestinationFinalize(d))
    return out as Data
}

private actor Calls {
    var count = 0
    private var held: CheckedContinuation<Void, Never>?
    private var started: CheckedContinuation<Void, Never>?
    func add() { count += 1 }
    /// Blocks the recogniser until `release`.
    func hold() async { await withCheckedContinuation { held = $0; started?.resume(); started = nil } }
    func waitUntilHeld() async { if held == nil { await withCheckedContinuation { started = $0 } } }
    func release() { held?.resume(); held = nil }
}

private let found = [TextLine(text: "seen", x: 0, y: 0, w: 1, h: 1)]

/// A note referencing a stored image, without going through `addImage`'s own enqueue.
@MainActor
private func noteWithImage(_ lib: Library) async throws -> (b: Browser, id: String, hash: String) {
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    let data = try png(drawn("x"))
    let hash = try await lib.run { try $0.addImage(bytes: data) }
    await b.edit(text: "![](wm-img://\(hash))\n")
    return (b, id, hash)
}

@MainActor
private func stored(_ lib: Library, _ id: String, _ hash: String) async throws -> MediaTextRecord? {
    try await lib.run { try $0.mediaText(noteId: id, hash: hash) }
}

@Test func recognisesDrawnText() async throws {
    let lines = try await TextRecognizer.lines(in: drawn("Waymark 2026"))
    let line = try #require(lines.first { $0.text.contains("Waymark") })
    #expect(line.y < 0.5, "top-left origin")
    #expect(line.x > 0 && line.x + line.w <= 1 && line.h > 0)
}

@MainActor @Test func queueStoresTextOnce() async throws {
    let lib = await openLibrary(), calls = Calls()
    let (_, id, hash) = try await noteWithImage(lib)
    let q = MediaTextQueue(library: lib) { _ in await calls.add(); return found }
    await q.enqueue(noteId: id, hash: hash, kind: .image)
    await q.enqueue(noteId: id, hash: hash, kind: .image)
    await q.idle()
    #expect(await calls.count == 1)
    #expect(try await stored(lib, id, hash) == .image(lines: found))
}

@MainActor @Test func queueSkipsPresentEntry() async throws {
    let lib = await openLibrary(), calls = Calls()
    let (_, id, hash) = try await noteWithImage(lib)
    try await lib.run { try $0.setMediaText(noteId: id, hash: hash, text: .image(lines: [])) }
    let q = MediaTextQueue(library: lib) { _ in await calls.add(); return found }
    await q.enqueue(noteId: id, hash: hash, kind: .image)
    await q.idle()
    #expect(await calls.count == 0)
    #expect(try await stored(lib, id, hash) == .image(lines: []))
}

@MainActor @Test func backfillFindsImportedImages() async throws {
    let lib = await openLibrary()
    let (_, id, hash) = try await noteWithImage(lib)
    let q = MediaTextQueue(library: lib) { _ in found }
    await q.pause()
    await q.backfill()
    await q.idle()
    #expect(try await stored(lib, id, hash) == nil)
    await q.resume()
    await q.idle()
    #expect(try await stored(lib, id, hash) == .image(lines: found))
}

@MainActor @Test func editDuringRecognitionKeepsTyping() async throws {
    let lib = await openLibrary(), calls = Calls()
    let (b, id, hash) = try await noteWithImage(lib)
    let q = MediaTextQueue(library: lib) { _ in await calls.hold(); return found }
    await q.enqueue(noteId: id, hash: hash, kind: .image)
    await calls.waitUntilHeld()
    let first = "![](wm-img://\(hash))\ntyped during"
    await b.edit(text: first)
    await calls.release()
    await q.idle()
    // The window's version token is now behind the media write.
    await b.edit(text: first + " and after")
    #expect(try await body(lib, id) == first + " and after")
    #expect(try await stored(lib, id, hash) == .image(lines: found))
}

@MainActor @Test func addedImageGetsItsText() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    let ref = try await b.addImage(png(drawn("Waymark 2026")))
    await lib.mediaText.idle()
    let hash = String(ref.dropFirst("![](wm-img://".count).dropLast())
    guard case .image(let lines) = try await stored(lib, id, hash) else { Issue.record("no text"); return }
    #expect(lines.contains { $0.text.contains("Waymark") })
}
