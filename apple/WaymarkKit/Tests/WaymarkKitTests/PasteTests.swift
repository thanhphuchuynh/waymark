#if os(macOS)
import AppKit
import Foundation
import Testing
@testable import WaymarkKit

func pngData() -> Data {
    let img = NSImage(size: NSSize(width: 2, height: 2), flipped: false) { r in NSColor.red.setFill(); r.fill(); return true }
    return NSBitmapImageRep(data: img.tiffRepresentation!)!.representation(using: .png, properties: [:])!
}

@MainActor @Test func anImageFileCopiedInFinderPastesAsAnImage() throws {
    let url = FileManager.default.temporaryDirectory.appending(path: "shot-\(UUID().uuidString).png")
    try pngData().write(to: url)
    let pb = NSPasteboard(name: .init("waymark-test-\(UUID().uuidString)"))
    pb.clearContents()
    pb.writeObjects([url as NSURL])
    pb.setString(url.lastPathComponent, forType: .string)   // Finder also puts the file name as text
    #expect(pastedImages(pb) == [pngData()])
}

@MainActor @Test func textThatMentionsAnImageStaysText() {
    let pb = NSPasteboard(name: .init("waymark-test-\(UUID().uuidString)"))
    pb.clearContents()
    pb.setString("![](wm-img://abc)", forType: .string)
    #expect(pastedImages(pb).isEmpty)
    pb.setData(pngData(), forType: .png)   // an image together with text: still text
    #expect(pastedImages(pb).isEmpty)
}
#endif
