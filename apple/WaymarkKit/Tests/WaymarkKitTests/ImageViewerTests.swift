import CoreGraphics
import Foundation
import ImageIO
import Testing
@testable import WaymarkKit

private func blankPNG() throws -> Data {
    let c = try #require(CGContext(data: nil, width: 8, height: 4, bitsPerComponent: 8, bytesPerRow: 0,
                                   space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
    let out = NSMutableData()
    let d = try #require(CGImageDestinationCreateWithData(out, "public.png" as CFString, 1, nil))
    CGImageDestinationAddImage(d, try #require(c.makeImage()), nil)
    #expect(CGImageDestinationFinalize(d))
    return out as Data
}

@MainActor @Test func viewerLinesComeFromMediaText() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    let data = try blankPNG()
    let hash = try await lib.run { try $0.addImage(bytes: data) }
    await b.edit(text: "![receipt](wm-img://\(hash))\n")
    let lines = [TextLine(text: "first", x: 0, y: 0, w: 1, h: 0.1), TextLine(text: "second", x: 0, y: 0.5, w: 1, h: 0.1)]
    try await lib.run { try $0.setMediaText(noteId: id, hash: hash, text: .image(lines: lines)) }
    let model = ImageViewerModel(library: lib, noteId: id, hash: hash)
    await model.load()
    #expect(model.lines == lines)
    #expect(model.copyText == "first\nsecond")
    #expect(model.data == data)
    let image = try #require(model.image)
    #expect((image.width, image.height) == (8, 4))
    await model.load()
    #expect(model.image === image, "decoded once")
    #expect(imageAlt(hash, in: "![receipt](wm-img://\(hash))") == "receipt")
}

@Test func insertIntoNoteAddsTextAfterImage() throws {
    func apply(_ body: String) -> String? {
        textInsertion("A\nB", afterImage: "abc", in: body).map {
            (body as NSString).replacingCharacters(in: NSRange(location: Int($0.edit.from), length: 0), with: $0.edit.insert)
        }
    }
    #expect(apply("![](wm-img://abc)") == "![](wm-img://abc)\n\nA\nB")
    #expect(apply("é ![x](wm-img://abc) tail\nnext\n") == "é ![x](wm-img://abc) tail\n\nA\nB\n\nnext\n")
    #expect(apply("![](wm-img://abc)\n\nnext") == "![](wm-img://abc)\n\nA\nB\n\nnext")
    #expect(apply("![](wm-img://other)") == nil)
    #expect(apply("`![](wm-img://abc)`") == nil)
}
